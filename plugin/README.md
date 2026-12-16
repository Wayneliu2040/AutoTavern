# AutoTavern Plugin System (`AutoTavern/plugin/`)

本目录用于集中管理**所有版本相关的强化学习训练策略、动作治理、奖励塑形、卡牌先验与外部考官插件**，以实现与上游 `AutoTavern` 引擎源码（`crates/`、`python/`、`tools/`、`tests/`）的**完全解耦**。

## 一、设计原则（为什么要放在 `AutoTavern/plugin/`）

1. **上游引擎零污染**：
   - `AutoTavern/crates/taverngym/` 与 `AutoTavern/python/taverngym/` 保持纯上游状态（仅含极少量只读 PyO3 桥接导出），不写入任何训练超参、奖励塑形或版本套路逻辑。
   - 后续上游发布 `37.4` / `38.0` 补丁时，直接 `git pull` / `rebase` 上游即可，零合并冲突。
2. **版本隔离（按补丁分目录）**：
   - 通用接口与加载器放在 `plugin/base.py` 与 `plugin/loader.py`；
   - 当前 37.2.2 版本的所有策略代码与配置文件集中在 `plugin/patch_37_2_2/` 下；
   - 未来升级新赛季时，只需新建 `plugin/patch_38_0/`，旧版本配置与实验可完整复现。
3. **不依赖 `trainer/`（单向依赖）**：
   - `AutoTavern/plugin/` 仅依赖 `numpy` 与 `taverngym`（通过 `taverngym.layout()` 动态获取观测偏移量），**绝不反向导入外层 `trainer/`**，也不硬编码任何数字 `CardId` 索引。
4. **默认关闭、100% 向后兼容**：
   - 不配置插件时，`trainer/train.py` 退回纯净原版 PPO；
   - 外层 `trainer/action_control.py` 与 `trainer/shaping.py` 保留轻量重导出垫片（shim），保证历史脚本与测试零破坏。

---

## 二、目录结构

```text
AutoTavern/plugin/
├── README.md                          # 本文档
├── __init__.py                        # 导出基类与动态加载器
├── base.py                            # 插件抽象协议：ActionMaskPlugin / RewardPlugin / EvalPlugin
├── loader.py                          # 基于 JSON 规格的动态插件加载器
└── patch_37_2_2/                      # 37.2.2 赛季专属策略插件包
    ├── __init__.py
    ├── action_control.py              # ActionCatalog、TurnActionMaskController、ActionStatsTracker
    ├── shaping.py                     # StrategyShaper / ShapingConfig（动态节奏与种族协同，含防 Cancel 刷分）
    ├── rewards.py                     # WinBoostRewardPlugin / MovePenaltyRewardPlugin / PaceArchetypeShapingPlugin
    ├── card_roles.json                # 37.2.2 Key 牌与翻倍引擎角色先验表（铜须/瑞文/达卡莱/法强/经济）
    └── configs/                       # 37.2.2 实验 JSON 配方（与主仓 configs/ 对齐）
        ├── stage0_baseline.json
        ├── stage0_pace_archetype.json
        └── stage1_8m_selfplay.json
```

---

## 三、核心插件协议（`plugin/base.py`）

| 插件类型 | 基类 | 核心方法 | 用途 |
| :--- | :--- | :--- | :--- |
| **动作掩码插件** | `ActionMaskPlugin` | `apply_mask()`, `record_step()` | 每回合 `Move`/`Freeze` 限次、动作空间治理 |
| **奖励变换插件** | `RewardPlugin` | `transform_rewards()`, `state_summary()` | 终局名次非线性重映射（`win_boost`）、`Move` 惩罚、回合级潜势塑形（PBRS）等 |
| **外部考官插件** | `EvalPlugin` | `evaluate()` | 周期/终局挂载真实场面库（`RealBoardBank`）或特定阵容压力测试 |

---

## 四、在 JSON 配置中使用插件

在训练配置文件（`--config <path.json>`）中，可直接通过 `reward_plugins` 和 `eval_plugins` 自由组合插件，无需修改 `trainer/train.py`：

```json
{
  "preset": "8m",
  "mode": "selfplay",
  "init_weights": null,
  "reward_plugins": [
    {
      "module": "plugin.patch_37_2_2.rewards",
      "class": "WinBoostRewardPlugin",
      "config": { "mode": "win_boost" }
    },
    {
      "module": "plugin.patch_37_2_2.rewards",
      "class": "MovePenaltyRewardPlugin",
      "config": { "penalty": -0.001 }
    },
    {
      "module": "plugin.patch_37_2_2.rewards",
      "class": "PaceArchetypeShapingPlugin",
      "config": {
        "pace_coef": 0.025,
        "pace_decay_steps": 15000000,
        "archetype_coef": 0.02,
        "archetype_decay_steps": 15000000
      }
    }
  ],
  "eval_plugins": []
}
```

> **向后兼容说明**：如果 JSON 未显式声明 `reward_plugins`，`trainer/train.py` 会自动根据旧字段（`reward_mode`、`move_penalty`、`pace_shaping_coef`、`archetype_shaping_coef`）装配对应的 `plugin.patch_37_2_2.rewards` 插件，原有命令行参数与历史配置无需修改即可继续运行。

---

## 五、后续扩展路线（Stage 2+）

新增任何策略实验，只需在 `plugin/patch_37_2_2/`（或新补丁目录）内新增文件并在 JSON 里挂载，**不修改上游 Rust 引擎与 `trainer/` 核心训练循环**：

1. **回合级 PBRS 插件**：实现 `RewardPlugin`，仅在回合切换帧按 $\gamma\Phi(s_t) - \Phi(s_{t-1})$ 结算几何成长 $\Delta\log(\text{Stats})$ 与引擎协同分（彻底免疫动作刷分）。
2. **卡牌角色先验矩阵**：基于 `card_roles.json` 离线生成 `[N_CARDS, K]` 角色特征矩阵，结合卡牌字符串 ID 动态映射，免疫版本索引变动。
3. **真实场面考官库（`RealBoardBank`）**：实现 `EvalPlugin`，读取本地实盘 `Power.log` 与主流吃鸡阵容模板，定期评估模型对阵真人 T1–T13 场面的胜率与存活回合。
4. **套路脚本 + 行为克隆热身（BC Warmstart）**：独立脚本产出标准 `.pt` 权重，通过 `trainer/train.py --init-weights <bc_init.pt>` 无缝起跑 PPO。
