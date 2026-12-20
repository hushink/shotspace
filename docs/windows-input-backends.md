# Windows 输入后端

本项目将 [winput 的消息与 HID 双后端思路](https://github.com/rpdg/winput/blob/master/README_CN.md)移植为当前运行时需要的 Rust 键鼠输入接口。默认配置为 `auto`：如果程序目录有可用的 `interception.dll` 且 Interception 驱动已安装，就使用 HID；否则沿用原来的 Enigo / SendInput。实际选中的后端写入运行日志。

设置环境变量 `SHOTSPACE_INPUT_BACKEND` 后启动软件，可明确选择：

| 值 | 输入方式 | 目标窗口要求 |
| --- | --- | --- |
| `auto` | HID 可用时使用 HID，否则 SendInput | 前台 |
| `sendinput` | 原有 Enigo / SendInput | 前台 |
| `message` | 向绑定窗口发送 `PostMessageW` 键鼠消息 | 可在后台，但游戏可能忽略 |
| `hid` | Interception 驱动发送设备输入；缺失时明确报错 | 前台，会移动真实光标 |

HID 模式只从可执行文件同目录加载 `interception.dll`。也可用 `SHOTSPACE_INTERCEPTION_DLL` 指定绝对路径；DLL 架构须与程序一致。驱动的安装和签名由使用者管理，程序不自动安装驱动。若希望后台操作，选 `message` 并在目标游戏内实测是否接收窗口消息；HID 本身不提供真正的后台定向输入，也不能保证绕过游戏的输入保护。

普通鼠标移动不再触发“检测到用户操作”暂停。实体鼠标按键、滚轮、键盘操作仍触发暂停，`Ctrl+Alt+F12` 仍是全局急停。HID 发送时只登记和忽略对应的一次键鼠事件，避免把本程序的 HID 输入误判成用户接管。

实现范围是当前自动化使用的点击、移动、右键寻路、按键和按键释放；没有移植 winput 的屏幕、窗口枚举等其他功能。
