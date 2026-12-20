//! Command execution: the single `dispatch` adapter plus every native effect a
//! command can trigger.
//!
//! [`crate::command::execute`] owns validation, routing, and outcome text;
//! `impl CommandEffects for Workbench` below performs the native side through
//! the private helpers in this module. Helpers that task or query code also
//! calls are `pub(super)`.

use std::collections::BTreeSet;

use tool_platform::native::block_on_transport;
use tool_platform::{PortDescriptor, PortId, SerialParity, SerialSettings, TransportBackend};
use tool_transport::SerialPortDescriptor;

use super::{Workbench, network_config_matches, pending, ssh_config_matches};
use crate::command::{AppCommand, CommandOutcome};
use crate::error::AppError;
use crate::query::{NetworkPortConfig, SshPortConfig};
use crate::send_plan::PlannedSend;
use crate::task::{TaskContext, TaskId, TaskKind, TaskResult};
use crate::task_model::cancel_deregistered_task;

impl Workbench {
    /// One command plan for both roots: [`crate::command::execute`] resolves
    /// validation, routing and outcome text; this adapter performs the native
    /// effects through [`crate::command::CommandEffects`].
    pub fn dispatch(&mut self, command: AppCommand) -> Result<CommandOutcome, AppError> {
        crate::command::execute(self, command).map_err(AppError::from)
    }

    // —— 以下是 `dispatch` 各命令分支的实现：只搬位置、不改判定，顺序与 dispatch 里的
    //    match 分支一致，便于与 wasm 侧 `WebApplication::dispatch` 逐条对照。

    /// 注册（或按 `display_name()` 就地覆盖）一个网络端口配置，并补上对应的端口描述符
    /// 表项：配置表是 `is_network_port` 的判定输入，描述符列表决定端口选择器里能看到谁。
    fn register_network_port(&mut self, config: NetworkPortConfig) {
        let name = config.display_name();
        if let Some(existing) = self
            .app_config
            .network_ports
            .iter_mut()
            .find(|existing| network_config_matches(existing, &name))
        {
            *existing = config;
        } else {
            self.app_config.network_ports.push(config);
        }
        if !self.ports.iter().any(|port| port.port_name == name) {
            self.ports.push(SerialPortDescriptor {
                port_name: name,
                port_type: tool_transport::PortType::Network,
            });
        }
    }

    /// 注册（或就地覆盖）一个 SSH 串口配置并补上对应描述符。
    fn register_ssh_port(&mut self, config: SshPortConfig) {
        let config = config.normalized();
        let name = config.display_name();
        if let Some(existing) = self
            .app_config
            .ssh_ports
            .iter_mut()
            .find(|existing| ssh_config_matches(existing, &name))
        {
            *existing = config;
        } else {
            self.app_config.ssh_ports.push(config);
        }
        if !self.ports.iter().any(|port| port.port_name == name) {
            self.ports.push(SerialPortDescriptor {
                port_name: name,
                port_type: tool_transport::PortType::Ssh,
            });
        }
    }

    /// 注销 SSH 串口配置并回收对应描述符。
    fn remove_ssh_port(&mut self, port: PortId) {
        let port = port.to_string();
        self.app_config
            .ssh_ports
            .retain(|config| !ssh_config_matches(config, &port));
        self.ports.retain(|descriptor| {
            descriptor.port_type != tool_transport::PortType::Ssh
                || self
                    .app_config
                    .ssh_ports
                    .iter()
                    .any(|config| config.display_name() == descriptor.port_name)
        });
    }

    /// 注销网络端口。两种形态都认（判定见 `network_config_matches`），之后再按剩余配置
    /// 回收 Network 类型的描述符，避免留下无人认领的端口表项。
    fn remove_network_port(&mut self, port: PortId) {
        let port = port.to_string();
        self.app_config
            .network_ports
            .retain(|config| !network_config_matches(config, &port));
        // 例外：描述符名由本端生成（`register_network_port` / `apply_ports`），恒为规范形，
        // 不是用户点名的形态 —— 那是另一个输入域，不走 `network_config_matches`。
        self.ports.retain(|descriptor| {
            descriptor.port_type != tool_transport::PortType::Network
                || self
                    .app_config
                    .network_ports
                    .iter()
                    .any(|config| config.display_name() == descriptor.port_name)
        });
    }

    /// 刷新串口列表。同一时刻只允许一个 `refresh_ports` 任务：重复提交复用已在跑的那个，
    /// 而不是再起一份互相覆盖结果的扫描。
    fn spawn_refresh_ports(&mut self) -> CommandOutcome {
        if let Some(task_id) = self.tasks.active_task_id(TaskKind::RefreshPorts.as_str()) {
            return pending(task_id, "正在刷新串口列表");
        }
        let backend = self.transport.clone();
        let task_id = self.tasks.spawn(TaskKind::RefreshPorts, move |_context| {
            block_on_transport(backend.list_known_ports())
                .map(TaskResult::PlatformPortsRefreshed)
                .map_err(|error| tool_platform::translate_error(&error))
        });
        pending(task_id, "正在刷新串口列表")
    }

    fn spawn_request_port(&mut self) -> CommandOutcome {
        // Native has no browser permission prompt. Returning the first
        // known port keeps the command portable while preserving the
        // user-driven request semantics on Web.
        if let Some(task_id) = self.tasks.active_task_id(TaskKind::RequestPort.as_str()) {
            return pending(task_id, "正在获取串口");
        }
        let backend = self.transport.clone();
        let task_id = self.tasks.spawn(TaskKind::RequestPort, move |_context| {
            block_on_transport(backend.request_port())
                .map(|port| TaskResult::PlatformPortsRefreshed(vec![port]))
                .map_err(|error| tool_platform::translate_error(&error))
        });
        pending(task_id, "正在获取串口")
    }

    /// 把当前串口参数写回应用配置，供后续 connect/reconnect 复用。
    fn apply_serial_settings(&mut self, settings: SerialSettings) {
        self.app_config.baud_rate = settings.baud_rate.to_string();
        self.app_config.data_bits = settings.data_bits.to_string();
        self.app_config.stop_bits = settings.stop_bits.to_string();
        self.app_config.parity = match settings.parity {
            SerialParity::None => "none",
            SerialParity::Odd => "odd",
            SerialParity::Even => "even",
        }
        .to_owned();
    }

    /// 关闭端口。两条路径都落在 `serial:{port}` 这条 per-port 有序队列上，于是「关闭」
    /// 不会与该端口上仍在排队的发送任务交错；网络端口走 transport 的阻塞关闭（自带
    /// 超时），真实串口走 platform backend 的 disconnect。
    fn disconnect_port(&mut self, port_name: String) -> CommandOutcome {
        // 注册过的端口一律换成规范名 `display_name()` 再进队列（理由见 `connect`）：否则
        // `Disconnect` 与仍在排队的 `SendText` 落在两条 `serial:{port}` 队列上，上面那句
        // 顺序保证就没了。
        let canonical = self
            .find_network_port(&port_name)
            .map(NetworkPortConfig::display_name)
            .or_else(|| {
                self.find_ssh_port(&port_name)
                    .map(SshPortConfig::display_name)
            });
        let is_network = canonical.is_some();
        let port_name = canonical.unwrap_or(port_name);
        let task_port = port_name.clone();
        let task_id = if is_network {
            let transport = self.transport.clone();
            self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::DisconnectNetwork,
                move |_context| {
                    transport
                        .close_port_blocking(&task_port, std::time::Duration::from_secs(3))
                        .map_err(|error| tool_transport::translate_error(&error))?;
                    Ok(TaskResult::Disconnected {
                        port_name: task_port,
                    })
                },
            )
        } else {
            let backend = self.transport.clone();
            let port = PortId::new(task_port.clone());
            self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::DisconnectSerial,
                move |_context| {
                    block_on_transport(backend.disconnect(port.clone()))
                        .map_err(|error| tool_platform::translate_error(&error))?;
                    Ok(TaskResult::TransportDisconnected { port })
                },
            )
        };
        pending(task_id, format!("正在关闭 {port_name}"))
    }

    fn cancel_reconnect(&mut self, port_name: String) {
        // `start_reconnect` 存的键与 `status_port` 的端口表都是规范形，这里必须同源，
        // 否则 `port_id()` 形态的取消请求找不到人（理由见 `connect`）。
        let port_name = self
            .find_network_port(&port_name)
            .map(NetworkPortConfig::display_name)
            .or_else(|| {
                self.find_ssh_port(&port_name)
                    .map(SshPortConfig::display_name)
            })
            .unwrap_or(port_name);
        let previous = self.reconnect_tasks.remove(&port_name);
        cancel_deregistered_task(previous, |task_id| {
            self.tasks.cancel(task_id);
        });
        // 自动重连在退避结束时会派发普通 Connect 任务；取消时若只摘掉
        // reconnect_tasks，仍在进行中的那次连接尝试仍会完成后台并占用端口。
        for kind in [TaskKind::ConnectSerial, TaskKind::ConnectNetwork] {
            if let Some(task_id) = self.tasks.active_task_id(kind.as_str()) {
                self.tasks.cancel(task_id);
            }
        }
        // 网络连接中也通过统一任务模型关闭，避免 CancelReconnect 在 UI 线程
        // 直接触碰 transport 生命周期。
        if self.transport.status_port(&port_name).connecting {
            let transport = self.transport.clone();
            let task_port = port_name.clone();
            self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::CancelReconnect,
                move |_context| {
                    transport.close_port(&task_port);
                    Ok(TaskResult::Disconnected {
                        port_name: task_port,
                    })
                },
            );
        }
    }

    pub(super) fn apply_platform_ports(&mut self, available: Vec<PortDescriptor>) {
        let ports = available
            .into_iter()
            .map(|port| SerialPortDescriptor {
                port_name: port.id.to_string(),
                port_type: tool_transport::PortType::Unknown,
            })
            .collect();
        self.apply_ports(ports);
    }

    pub(super) fn apply_ports(&mut self, available: Vec<SerialPortDescriptor>) {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for descriptor in available {
            seen.insert(descriptor.port_name.clone());
            if !self
                .ports
                .iter()
                .any(|port| port.port_name == descriptor.port_name)
            {
                self.ports.push(descriptor);
            }
        }
        self.ports.retain(|port| {
            matches!(
                port.port_type,
                tool_transport::PortType::Network | tool_transport::PortType::Ssh
            ) || seen.contains(&port.port_name)
        });
        for ssh in &self.app_config.ssh_ports {
            let name = ssh.display_name();
            if !self.ports.iter().any(|port| port.port_name == name) {
                self.ports.push(SerialPortDescriptor {
                    port_name: name,
                    port_type: tool_transport::PortType::Ssh,
                });
            }
        }
        for network in &self.app_config.network_ports {
            let name = network.display_name();
            if !self.ports.iter().any(|port| port.port_name == name) {
                self.ports.push(SerialPortDescriptor {
                    port_name: name,
                    port_type: tool_transport::PortType::Network,
                });
            }
        }
        self.ports.sort_by(|a, b| {
            tool_transport::natural_sort_key(&a.port_name)
                .cmp(&tool_transport::natural_sort_key(&b.port_name))
        });
    }

    fn connect(
        &mut self,
        port_name: &str,
        settings: SerialSettings,
    ) -> Result<CommandOutcome, AppError> {
        let ssh = self.find_ssh_port(port_name).cloned();
        let network = self.find_network_port(port_name).cloned();
        let target_name = ssh
            .as_ref()
            .map(SshPortConfig::display_name)
            .or_else(|| network.as_ref().map(NetworkPortConfig::display_name))
            .unwrap_or_else(|| port_name.to_owned());
        for open in self.transport.open_ports() {
            if open != target_name {
                self.transport.close_port(&open);
            }
        }
        if let Some(registered) = ssh {
            let port_name = registered.display_name();
            let transport = self.transport.clone();
            let task_port = port_name.clone();
            let task_id = self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::ConnectNetwork,
                move |_context| {
                    transport
                        .open_ssh_serial(registered)
                        .map(|_| TaskResult::Connected {
                            port_name: task_port,
                        })
                        .map_err(|error| tool_transport::translate_error(&error))
                },
            );
            return Ok(pending(task_id, format!("正在连接 {port_name}（SSH）")));
        }
        if let Some(registered) = network {
            // 之后一律用规范名 `display_name()`，两个理由各管一半：
            // - `TransportManager` 的端口表以它为键（`open_network_serial` 自己从配置算），
            //   把 `network://…` 留在写回的选中端口里，下一句发送就会在 `enqueue_command`
            //   上拿到 `PortNotOpen` —— 那是把「连不上」换成「连上了但发不出」。
            // - 队列键 `serial:{port}` 也必须同源，否则同一端口换个形态点名就落到另一条
            //   队列上，`spawn_ordered` 保证的「关闭不与仍在排队的发送交错」静默失效。
            let port_name = registered.display_name();
            let transport = self.transport.clone();
            let net = registered;
            let task_port = port_name.clone();
            let task_id = self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::ConnectNetwork,
                move |_context| {
                    transport
                        .open_network_serial(net)
                        .map(|_| TaskResult::Connected {
                            port_name: task_port,
                        })
                        .map_err(|error| tool_transport::translate_error(&error))
                },
            );
            Ok(pending(task_id, format!("正在连接 {port_name}")))
        } else {
            let task_port = port_name.to_owned();
            let backend = self.transport.clone();
            let port = PortId::new(task_port.clone());
            let task_id = self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                TaskKind::ConnectSerial,
                move |_context| {
                    block_on_transport(backend.connect(port.clone(), settings))
                        .map_err(|error| tool_platform::translate_error(&error))?;
                    Ok(TaskResult::TransportConnected { port })
                },
            );
            Ok(pending(task_id, format!("正在打开 {port_name}")))
        }
    }

    /// 交互模式按键直达：不进入 UI 任务队列，立即把原始字节交给端口 worker。
    pub fn send_interactive_bytes(
        &self,
        port_name: &str,
        bytes: Vec<u8>,
    ) -> Result<(), crate::command::CommandError> {
        let canonical = self
            .find_ssh_port(port_name)
            .map(SshPortConfig::display_name)
            .or_else(|| {
                self.find_network_port(port_name)
                    .map(NetworkPortConfig::display_name)
            })
            .unwrap_or_else(|| port_name.to_owned());
        self.transport.send_to(&canonical, bytes).map_err(|error| {
            crate::command::CommandError::Transport(tool_transport::translate_error(&error))
        })
    }

    pub(super) fn platform_serial_settings(&self) -> SerialSettings {
        SerialSettings {
            baud_rate: self.app_config.baud_rate.parse().unwrap_or(115_200),
            data_bits: self.app_config.data_bits.parse().unwrap_or(8),
            stop_bits: self.app_config.stop_bits.parse().unwrap_or(1),
            parity: match self.app_config.parity.as_str() {
                "odd" => SerialParity::Odd,
                "even" => SerialParity::Even,
                _ => SerialParity::None,
            },
        }
    }

    /// 按 `port_name` 取出对应的已注册网络端口配置；两种形态都认，判定见
    /// `network_config_matches`。调用方拿它做两件事：认出网络端口、以及把名字换成
    /// 规范形 `display_name()`（`TransportManager` 与 `serial:{port}` 队列都以它为键）。
    fn find_network_port(&self, port_name: &str) -> Option<&NetworkPortConfig> {
        self.app_config
            .network_ports
            .iter()
            .find(|config| network_config_matches(config, port_name))
    }

    fn find_ssh_port(&self, port_name: &str) -> Option<&SshPortConfig> {
        self.app_config
            .ssh_ports
            .iter()
            .find(|config| ssh_config_matches(config, port_name))
    }

    /// 「这条命令的端口是不是已注册的网络端口」—— 结论只作为 `plan_send` 的 `is_network`
    /// 实参，本平台不再自己决定任务种类。两种形态与它为什么不会误命中串口名，见
    /// `network_config_matches`。
    fn is_network_port(&self, port_name: &str) -> bool {
        self.find_network_port(port_name).is_some()
    }

    fn is_ssh_port(&self, port_name: &str) -> bool {
        self.find_ssh_port(port_name).is_some()
    }

    /// 按 `plan_send` 算出的种类与字节投递。走哪个后端由 `PlannedSend::targets_network_port()`
    /// 决定（那是 `send_plan` 里被单测钉住的判定），本平台不再比一次字符串，
    /// 也不再对照一次端口名单。
    fn send_transport_bytes(
        &mut self,
        port_name: String,
        plan: PlannedSend,
    ) -> Result<CommandOutcome, AppError> {
        let to_network = plan.targets_network_port();
        let PlannedSend { task_kind, bytes } = plan;
        if to_network {
            // 一律换成规范名再进队列、再交给 transport（理由见 `connect`）。
            let port_name = self
                .find_network_port(&port_name)
                .map(NetworkPortConfig::display_name)
                .or_else(|| {
                    self.find_ssh_port(&port_name)
                        .map(SshPortConfig::display_name)
                })
                .unwrap_or(port_name);
            let transport = self.transport.clone();
            let task_port = port_name.clone();
            let task_id = self.tasks.spawn_ordered(
                format!("serial:{task_port}"),
                task_kind,
                move |_context| {
                    transport
                        .send_to(&task_port, bytes.clone())
                        .map_err(|error| tool_transport::translate_error(&error))?;
                    Ok(TaskResult::TransportSent {
                        port: PortId::new(task_port),
                        bytes: bytes.len(),
                    })
                },
            );
            return Ok(pending(task_id, format!("正在发送到 {port_name}")));
        }

        let port_name = self
            .find_ssh_port(&port_name)
            .map(SshPortConfig::display_name)
            .unwrap_or(port_name);
        let backend = self.transport.clone();
        let port = PortId::new(port_name.clone());
        let byte_count = bytes.len();
        let task_id =
            self.tasks
                .spawn_ordered(format!("serial:{port_name}"), task_kind, move |_context| {
                    block_on_transport(TransportBackend::send(&backend, port.clone(), bytes))
                        .map_err(|error| tool_platform::translate_error(&error))?;
                    Ok(TaskResult::TransportSent {
                        port,
                        bytes: byte_count,
                    })
                });
        Ok(pending(task_id, format!("正在发送到 {port_name}")))
    }

    fn set_transport_signal(
        &mut self,
        port_name: String,
        value: bool,
        dtr: bool,
    ) -> Result<CommandOutcome, AppError> {
        if self.is_network_port(&port_name) {
            return Err(AppError::Transport("网络端口不支持 DTR/RTS".to_owned()));
        }
        if self.is_ssh_port(&port_name) {
            return Err(AppError::Transport("SSH 端口不支持 DTR/RTS".to_owned()));
        }
        let backend = self.transport.clone();
        let port = PortId::new(port_name.clone());
        let task_port = port.clone();
        let task_id = self.tasks.spawn_ordered(
            format!("serial:{port_name}"),
            if dtr {
                TaskKind::SetDtr
            } else {
                TaskKind::SetRts
            },
            move |_context| {
                let result = if dtr {
                    block_on_transport(TransportBackend::set_dtr(&backend, port, value))
                } else {
                    block_on_transport(TransportBackend::set_rts(&backend, port, value))
                };
                result.map_err(|error| tool_platform::translate_error(&error))?;
                Ok(TaskResult::TransportSignalChanged { port: task_port })
            },
        );
        Ok(pending(
            task_id,
            format!("正在设置 {}", if dtr { "DTR" } else { "RTS" }),
        ))
    }

    fn start_reconnect(&mut self, port_name: String) -> Result<CommandOutcome, AppError> {
        let ssh = self.find_ssh_port(&port_name).cloned();
        let network = self.find_network_port(&port_name).cloned();
        // 注册过的端口一律换成规范名（理由见 `connect`）：这里的队列键与 `reconnect_tasks`
        // 的键必须同源，否则同一端口两种形态点名会各起一个重连循环。
        let port_name = if let Some(config) = &ssh {
            config.display_name()
        } else if let Some(config) = &network {
            config.display_name()
        } else {
            port_name
        };
        // 登记前先取消该端口上已挂着的那个循环，规则与理由见 `cancel_deregistered_task`。
        let previous = self.reconnect_tasks.remove(&port_name);
        cancel_deregistered_task(previous, |task_id| {
            self.tasks.cancel(task_id);
        });

        let delegated = ssh.is_some() || network.is_some();
        let backend = self.transport.clone();
        let serial_settings = (!delegated).then(|| self.platform_serial_settings());
        let task_port = port_name.clone();
        let task_id = self.tasks.spawn_ordered(
            format!("serial:{port_name}"),
            if delegated {
                TaskKind::ReconnectNetwork
            } else {
                TaskKind::ReconnectSerial
            },
            move |context: TaskContext| {
                let port = PortId::new(task_port.clone());
                // 一次尝试，不重试。原先这里是一段「3 秒预算 + 10ms 轮询」的循环，判据是
                // `Io(WouldBlock)` —— 而这条通道上**没有任何生产者**：串口的 kind 在
                // `platform/src/native.rs::operation_error` 就被折成字符串，
                // `open_network_serial` 在连接失败时也照旧返回 `Ok`。循环因此恒等于"一次 open"，
                // 只是把失败结果压在手里最多 3 秒。真要重试的是**自动重连**那一套
                // （`crates/app/src/reconnect.rs`：真退避 + 上限 + 可取消）；手动重连失败就立刻
                // 把中文原因交给用户，不在这里假装等待。
                context
                    .check_cancelled()
                    .map_err(|_| "重连已取消".to_owned())?;

                let transport = backend.clone();
                if let Some(ssh) = ssh {
                    return transport
                        .open_ssh_serial(ssh)
                        .map(|_| TaskResult::Reconnected {
                            port_name: task_port,
                        })
                        .map_err(|error| tool_transport::translate_error(&error));
                }
                if let Some(network) = network {
                    return transport
                        .open_network_serial(network)
                        .map(|_| TaskResult::Reconnected {
                            port_name: task_port,
                        })
                        .map_err(|error| tool_transport::translate_error(&error));
                }
                block_on_transport(backend.disconnect(port.clone()))
                    .and_then(|()| {
                        block_on_transport(
                            backend.connect(port.clone(), serial_settings.unwrap_or_default()),
                        )
                    })
                    .map_err(|error| tool_platform::translate_error(&error))?;
                Ok(TaskResult::TransportConnected { port })
            },
        );
        self.reconnect_tasks.insert(port_name.clone(), task_id);
        Ok(pending(task_id, format!("正在重连 {port_name}")))
    }
}

impl crate::command::CommandEffects for Workbench {
    fn refresh_ports(&mut self) -> Result<CommandOutcome, crate::command::CommandError> {
        Ok(self.spawn_refresh_ports())
    }

    fn request_port(&mut self) -> Result<CommandOutcome, crate::command::CommandError> {
        Ok(self.spawn_request_port())
    }

    fn register_network_port(
        &mut self,
        config: NetworkPortConfig,
    ) -> Result<(), crate::command::CommandError> {
        Workbench::register_network_port(self, config);
        Ok(())
    }

    fn remove_network_port(&mut self, port: PortId) -> Result<(), crate::command::CommandError> {
        Workbench::remove_network_port(self, port);
        Ok(())
    }

    fn register_ssh_port(
        &mut self,
        config: SshPortConfig,
    ) -> Result<(), crate::command::CommandError> {
        Workbench::register_ssh_port(self, config);
        Ok(())
    }

    fn remove_ssh_port(&mut self, port: PortId) -> Result<(), crate::command::CommandError> {
        Workbench::remove_ssh_port(self, port);
        Ok(())
    }

    fn connect(
        &mut self,
        port: PortId,
        settings: SerialSettings,
    ) -> Result<CommandOutcome, crate::command::CommandError> {
        Workbench::connect(self, port.as_str(), settings).map_err(Into::into)
    }

    fn apply_serial_settings(&mut self, settings: SerialSettings) {
        Workbench::apply_serial_settings(self, settings);
    }

    fn disconnect(&mut self, port: PortId) -> Result<CommandOutcome, crate::command::CommandError> {
        Ok(self.disconnect_port(port.to_string()))
    }

    fn reconnect(&mut self, port: PortId) -> Result<CommandOutcome, crate::command::CommandError> {
        self.start_reconnect(port.to_string()).map_err(Into::into)
    }

    fn cancel_reconnect(
        &mut self,
        port: PortId,
    ) -> Result<CommandOutcome, crate::command::CommandError> {
        Workbench::cancel_reconnect(self, port.to_string());
        Ok(CommandOutcome::Done)
    }

    fn cancel_task(&mut self, task_id: TaskId) -> bool {
        self.tasks.cancel(task_id)
    }

    fn is_network_port(&self, port: &PortId) -> bool {
        Workbench::is_network_port(self, port.as_str())
    }

    fn send_planned(
        &mut self,
        port: PortId,
        plan: PlannedSend,
    ) -> Result<CommandOutcome, crate::command::CommandError> {
        self.send_transport_bytes(port.to_string(), plan)
            .map_err(Into::into)
    }

    fn set_signal(
        &mut self,
        port: PortId,
        value: bool,
        dtr: bool,
    ) -> Result<CommandOutcome, crate::command::CommandError> {
        self.set_transport_signal(port.to_string(), value, dtr)
            .map_err(Into::into)
    }

    fn enable_plugin(&mut self, plugin_id: String) -> Result<(), crate::command::CommandError> {
        self.plugin_manager
            .enable(&plugin_id)
            .map_err(|e| crate::command::CommandError::Plugin(tool_extension::translate_error(&e)))
    }

    fn disable_plugin(&mut self, plugin_id: String) -> Result<(), crate::command::CommandError> {
        self.plugin_manager
            .disable(&plugin_id)
            .map_err(|e| crate::command::CommandError::Plugin(tool_extension::translate_error(&e)))
    }

    fn reload_plugins(&mut self) -> Result<CommandOutcome, crate::command::CommandError> {
        Ok(self.spawn_reload_plugins())
    }

    fn discover_plugins(
        &mut self,
        roots: Vec<std::path::PathBuf>,
    ) -> Result<CommandOutcome, crate::command::CommandError> {
        Ok(self.spawn_discover_plugins(roots))
    }

    fn execute_plugin_command(
        &mut self,
        plugin_id: String,
        command_id: String,
        context: serde_json::Value,
    ) -> Result<(), crate::command::CommandError> {
        self.publish_plugin_command(plugin_id, command_id, context);
        Ok(())
    }

    fn set_terminal_merge_window(&mut self, ms: u64) {
        self.app_config.terminal_merge_window_ms = ms;
    }

    fn set_terminal_max_entries(&mut self, max: usize) {
        self.app_config.terminal_max_entries = max;
    }
}
