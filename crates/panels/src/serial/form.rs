//! 串口表单：线路参数、DTR/RTS 与发送输入。
//!
//! 输入：[`SerialView`] 的可变 UI 状态；输出：通过 `actions` 追加的
//! [`SerialAction`]。不变量：设置只在被传输层接受后才生效；本模块只改 UI
//! 缓冲区（发送文本、DTR/RTS 勾选），不直接触碰串口。

use egui::Ui;
use tool_platform::{SerialParity, SerialSettings};

use super::{SerialAction, SerialPanel, SerialView};

impl SerialPanel {
    /// Render DTR/RTS controls for the currently connected port.
    pub fn signal_ui(ui: &mut Ui, view: &mut SerialView<'_>, actions: &mut Vec<SerialAction>) {
        if let Some(port) = view.connected {
            ui.horizontal_wrapped(|ui| {
                let dtr_changed = ui.checkbox(view.dtr, "DTR").changed();
                if dtr_changed && view.capabilities.set_dtr {
                    actions.push(SerialAction::SetDtr {
                        port: port.to_owned(),
                        value: *view.dtr,
                    });
                }
                let rts_changed = ui.checkbox(view.rts, "RTS").changed();
                if rts_changed && view.capabilities.set_rts {
                    actions.push(SerialAction::SetRts {
                        port: port.to_owned(),
                        value: *view.rts,
                    });
                }
            });
        }
    }

    pub fn settings_ui(ui: &mut Ui, settings: &mut SerialSettings) {
        // The settings row is also used inside the shared left Dock. At
        // roughly 500px of usable width four default ComboBox widths are
        // enough to push parity outside the card. Keep the same one-row
        // composition with a compact width breakpoint instead of relying on
        // horizontal_wrapped to hide the last control below the next section.
        let combo_width = if ui.available_width() < 620.0 {
            88.0
        } else {
            118.0
        };
        ui.horizontal_wrapped(|ui| {
            // 四个参数各带字段名；原先只有最前面的「串口参数」一个标签，
            // 读起来像「串口参数 115200 8 1 无」一整串数值。
            ui.label("波特率");
            crate::design::combo_slot(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("shared-serial-baud-rate")
                    .width(combo_width)
                    .selected_text(settings.baud_rate.to_string())
                    .show_ui(ui, |ui| {
                        for baud_rate in [
                            9_600, 19_200, 38_400, 57_600, 115_200, 230_400, 460_800, 921_600,
                            1_000_000, 2_000_000, 3_000_000,
                        ] {
                            ui.selectable_value(
                                &mut settings.baud_rate,
                                baud_rate,
                                baud_rate.to_string(),
                            );
                        }
                    });
            });
            ui.label("数据位");
            crate::design::combo_slot(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("shared-serial-data-bits")
                    .width(combo_width)
                    .selected_text(settings.data_bits.to_string())
                    .show_ui(ui, |ui| {
                        for data_bits in [5, 6, 7, 8] {
                            ui.selectable_value(
                                &mut settings.data_bits,
                                data_bits,
                                data_bits.to_string(),
                            );
                        }
                    });
            });
            ui.label("停止位");
            crate::design::combo_slot(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("shared-serial-stop-bits")
                    .width(combo_width)
                    .selected_text(settings.stop_bits.to_string())
                    .show_ui(ui, |ui| {
                        for stop_bits in [1, 2] {
                            ui.selectable_value(
                                &mut settings.stop_bits,
                                stop_bits,
                                stop_bits.to_string(),
                            );
                        }
                    });
            });
            ui.label("校验");
            crate::design::combo_slot(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("shared-serial-parity")
                    .width(combo_width)
                    .selected_text(parity_label(settings.parity))
                    .show_ui(ui, |ui| {
                        for parity in [SerialParity::None, SerialParity::Odd, SerialParity::Even] {
                            ui.selectable_value(&mut settings.parity, parity, parity_label(parity));
                        }
                    });
            });
        });
    }

    pub fn sender_ui(ui: &mut Ui, view: &mut SerialView<'_>, actions: &mut Vec<SerialAction>) {
        let Some(port) = view.connected else {
            ui.colored_label(crate::theme::text_secondary(), "请先连接串口后再发送数据");
            return;
        };
        ui.horizontal(|ui| {
            ui.selectable_value(view.tx_hex, false, "TEXT");
            ui.selectable_value(view.tx_hex, true, "HEX");
            ui.text_edit_singleline(view.send_input);
            if ui
                .add_enabled(view.capabilities.send, egui::Button::new("发送"))
                .clicked()
            {
                if *view.tx_hex {
                    actions.push(SerialAction::SendHex {
                        port: port.to_owned(),
                        hex: view.send_input.clone(),
                    });
                } else {
                    actions.push(SerialAction::SendText {
                        port: port.to_owned(),
                        text: view.send_input.clone(),
                    });
                }
            }
        });
    }
}

fn parity_label(parity: SerialParity) -> &'static str {
    match parity {
        SerialParity::None => "无",
        SerialParity::Odd => "奇",
        SerialParity::Even => "偶",
    }
}
