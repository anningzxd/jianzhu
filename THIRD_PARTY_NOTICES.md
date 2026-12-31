# 第三方数据与许可说明

本项目内置的离线词典文件 `src-tauri/resources/dict.sqlite` 由 `scripts/build_dict.py` 从以下公开数据构建。

## 1. 教育部《重編國語辭典修訂本》

- 来源：中華民國教育部终身教育司，经 [g0v/moedict-data](https://github.com/g0v/moedict-data) 转制的 `dict-revised.json.xz` 获取。
- 官方页面：<https://language.moe.gov.tw/001/Upload/Files/site_content/M0001/respub/index.html>
- 授权：**创用 CC — 姓名标示 — 禁止改作 台湾 3.0 版（CC BY-ND 3.0 TW）**。
- 使用方式：本工具在“本地词典”与“词典参考”中原样呈现其词条释义、异体对应与书证，不改写释义内容，并在界面与导出内容中注明来源。完整授权说明请以教育部官方页面为准：<https://language.moe.gov.tw/001/Upload/Files/site_content/M0001/respub/index.html>。
- 注意：若需再分发本词典数据或用于商业产品，请自行核对 CC BY-ND 3.0 TW 的完整条款与教育部的使用说明。

## 2. Unicode Han Database (Unihan)

- 来源：Unicode Consortium，<https://www.unicode.org/Public/UCD/latest/ucd/Unihan.zip>
- 用途：冷僻字与简体字的拼音候选、英文释义，以及简化字到传统字的对应关系。
- 授权：**Unicode License v3**，<https://www.unicode.org/license.txt>。

## 3. 其他说明

- 应用界面、划词取词、AI 解读与摘抄管理代码为本项目原创。
- 取词交互参考了开源项目 STranslate 的公开设计思路（MIT），未复制其源代码。
- AI 生成的注音、释义与翻译由用户自行配置的第三方模型服务产生，不代表本项目立场，也不保证完全准确。
