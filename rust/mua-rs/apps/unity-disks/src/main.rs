//! Disks (`unity-disks`) — Native Rust Modern Unity App (MUA)
//! Full Disk & Partition Manager powered by `lsblk -J`, visual Cairo partition bar,
//! `udisksctl` mount/unmount/ISO loop-setup, `pkexec mkfs.*` formatting, `parted` resize/delete,
//! and `smartctl` SMART health diagnostics.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Debug)]
struct PartitionInfo {
    name: String,
    dev_path: String,
    size: u64,
    fstype: String,
    mountpoint: String,
    label: String,
    uuid: String,
    part_num: Option<u32>,
}

#[derive(Clone, Debug)]
struct DiskInfo {
    name: String,
    dev_path: String,
    size: u64,
    model: String,
    kind: String,
    removable: bool,
    partitions: Vec<PartitionInfo>,
}

fn extract_part_number(disk_name: &str, part_name: &str) -> Option<u32> {
    let suffix = part_name.strip_prefix(disk_name)?;
    let digits = suffix.trim_start_matches('p');
    digits.parse::<u32>().ok()
}

fn json_u64(v: Option<&serde_json::Value>) -> u64 {
    match v {
        Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(serde_json::Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn json_str(v: Option<&serde_json::Value>) -> String {
    v.and_then(|x| x.as_str()).unwrap_or("").trim().to_string()
}

fn json_bool(v: Option<&serde_json::Value>) -> bool {
    match v {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        Some(serde_json::Value::String(s)) => s == "1" || s.eq_ignore_ascii_case("true"),
        _ => false,
    }
}

fn query_disks() -> Vec<DiskInfo> {
    let Some(raw) = cmd_output(
        "lsblk",
        &[
            "-J",
            "-b",
            "-o",
            "NAME,SIZE,FSTYPE,MOUNTPOINT,LABEL,MODEL,TYPE,RM,UUID",
        ],
    ) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(devs) = val.get("blockdevices").and_then(|v| v.as_array()) else {
        return Vec::new();
    };

    let mut disks = Vec::new();
    for d in devs {
        let dtype = json_str(d.get("type"));
        let name = json_str(d.get("name"));
        if dtype != "disk" && dtype != "loop" && dtype != "rom" {
            continue;
        }
        // Skip empty snap loopbacks unless mounted or named iso
        let size = json_u64(d.get("size"));
        let mount_top = json_str(d.get("mountpoint"));
        if dtype == "loop" && mount_top.starts_with("/snap/") {
            continue;
        }
        if size == 0 && dtype != "rom" {
            continue;
        }

        let model_raw = json_str(d.get("model"));
        let model = if !model_raw.is_empty() {
            model_raw
        } else if dtype == "loop" {
            "Loop / Mounted Image".to_string()
        } else if dtype == "rom" {
            "Optical Drive".to_string()
        } else {
            format!("Block Device ({name})")
        };
        let removable = json_bool(d.get("rm"));
        let mut partitions = Vec::new();

        if let Some(children) = d.get("children").and_then(|c| c.as_array()) {
            for ch in children {
                let cname = json_str(ch.get("name"));
                partitions.push(PartitionInfo {
                    part_num: extract_part_number(&name, &cname),
                    dev_path: format!("/dev/{cname}"),
                    name: cname,
                    size: json_u64(ch.get("size")),
                    fstype: json_str(ch.get("fstype")),
                    mountpoint: json_str(ch.get("mountpoint")),
                    label: json_str(ch.get("label")),
                    uuid: json_str(ch.get("uuid")),
                });
            }
        } else {
            // Whole-disk filesystem (e.g. ISO loop or unpartitioned USB)
            let fs = json_str(d.get("fstype"));
            if !fs.is_empty() || !mount_top.is_empty() {
                partitions.push(PartitionInfo {
                    part_num: None,
                    dev_path: format!("/dev/{name}"),
                    name: name.clone(),
                    size,
                    fstype: fs,
                    mountpoint: mount_top,
                    label: json_str(d.get("label")),
                    uuid: json_str(d.get("uuid")),
                });
            }
        }

        disks.push(DiskInfo {
            dev_path: format!("/dev/{name}"),
            name,
            size,
            model,
            kind: dtype,
            removable,
            partitions,
        });
    }
    disks
}

fn disk_icon_name(d: &DiskInfo) -> &'static str {
    if d.kind == "loop" || d.kind == "rom" {
        "media-optical"
    } else if d.removable {
        "drive-removable-media-usb"
    } else if d.name.starts_with("nvme") {
        "drive-harddisk-solidstate"
    } else {
        "drive-harddisk"
    }
}

fn fs_color(fstype: &str, idx: usize) -> (f64, f64, f64) {
    match fstype.to_lowercase().as_str() {
        "ext4" | "ext3" | "ext2" => (0.24, 0.62, 0.92),
        "btrfs" => (0.30, 0.80, 0.56),
        "vfat" | "fat32" | "fat16" => (0.94, 0.72, 0.24),
        "ntfs" => (0.64, 0.44, 0.92),
        "exfat" => (0.92, 0.48, 0.28),
        "swap" => (0.86, 0.34, 0.42),
        "iso9660" | "udf" => (0.36, 0.78, 0.86),
        _ => {
            const PALETTE: [(f64, f64, f64); 5] = [
                (0.42, 0.64, 0.88),
                (0.46, 0.76, 0.54),
                (0.84, 0.58, 0.34),
                (0.68, 0.50, 0.84),
                (0.54, 0.60, 0.68),
            ];
            PALETTE[idx % PALETTE.len()]
        }
    }
}

fn run_bg_cmd<F: Fn(bool, String) + 'static>(
    prog: String,
    args: Vec<String>,
    on_done: F,
) {
    let (tx, rx) = mpsc::channel::<(bool, String)>();
    std::thread::spawn(move || {
        let res = match Command::new(&prog).args(&args).output() {
            Ok(out) => {
                let mut combined = String::from_utf8_lossy(&out.stdout).to_string();
                let err = String::from_utf8_lossy(&out.stderr);
                if !err.trim().is_empty() {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str(&err);
                }
                (out.status.success(), combined.trim().to_string())
            }
            Err(e) => (false, format!("Failed to execute {prog}: {e}")),
        };
        let _ = tx.send(res);
    });
    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok((ok, text)) => {
            on_done(ok, text);
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

struct DisksState {
    win: Rc<MuaWindow>,
    disks: RefCell<Vec<DiskInfo>>,
    selected_disk: Cell<usize>,
    selected_part: RefCell<Option<usize>>,
    bar_rects: RefCell<Vec<(f64, f64, usize)>>,
    active_menu: RefCell<Option<gtk::Menu>>,

    sidebar_box: gtk::Box,
    disk_title_lbl: gtk::Label,
    disk_meta_lbl: gtk::Label,
    part_bar: gtk::DrawingArea,
    part_store: gtk::ListStore,
    part_tree: gtk::TreeView,
    status_lbl: gtk::Label,
    btn_mount: gtk::Button,
    btn_unmount: gtk::Button,
}

impl DisksState {
    fn current_disk(&self) -> Option<DiskInfo> {
        let disks = self.disks.borrow();
        disks.get(self.selected_disk.get()).cloned()
    }

    fn current_part(&self) -> Option<PartitionInfo> {
        let d = self.current_disk()?;
        let idx = (*self.selected_part.borrow())?;
        d.partitions.get(idx).cloned()
    }

    fn reload_disks(self: &Rc<Self>) {
        self.status_lbl.set_text("Scanning block devices (lsblk)…");
        let disks = query_disks();
        let prev_name = self.current_disk().map(|d| d.name);
        let new_idx = prev_name
            .and_then(|nm| disks.iter().position(|d| d.name == nm))
            .unwrap_or(0);
        *self.disks.borrow_mut() = disks;
        self.selected_disk.set(new_idx);
        *self.selected_part.borrow_mut() = None;
        self.rebuild_sidebar();
        self.render_selected_disk();
    }

    fn rebuild_sidebar(self: &Rc<Self>) {
        for ch in self.sidebar_box.children() {
            self.sidebar_box.remove(&ch);
        }
        let disks = self.disks.borrow().clone();
        let active_idx = self.selected_disk.get();
        if disks.is_empty() {
            let l = gtk::Label::new(Some("No block devices detected"));
            l.style_context().add_class("mua-dim");
            self.sidebar_box.pack_start(&l, false, false, 8);
        }
        for (i, d) in disks.iter().enumerate() {
            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-tile");
            if i == active_idx {
                btn.style_context().add_class("mua-btn-accent");
            }
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            hb.set_border_width(4);
            hb.pack_start(&load_icon_widget(disk_icon_name(d), 26), false, false, 0);
            let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let t = gtk::Label::new(None);
            t.set_xalign(0.0);
            t.set_ellipsize(pango::EllipsizeMode::End);
            t.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&d.model)));
            let sub = gtk::Label::new(Some(&format!(
                "{}  •  {}",
                d.dev_path,
                format_bytes(d.size)
            )));
            sub.set_xalign(0.0);
            sub.style_context().add_class("mua-dim");
            col.pack_start(&t, false, false, 0);
            col.pack_start(&sub, false, false, 0);
            hb.pack_start(&col, true, true, 0);
            btn.add(&hb);

            let st = self.clone();
            btn.connect_clicked(move |_| {
                st.selected_disk.set(i);
                *st.selected_part.borrow_mut() = None;
                st.rebuild_sidebar();
                st.render_selected_disk();
            });
            self.sidebar_box.pack_start(&btn, false, false, 2);
        }
        self.sidebar_box.show_all();
    }

    fn render_selected_disk(&self) {
        self.part_store.clear();
        let Some(d) = self.current_disk() else {
            self.disk_title_lbl.set_text("No Drive Selected");
            self.disk_meta_lbl.set_text("");
            self.part_bar.queue_draw();
            return;
        };

        self.disk_title_lbl.set_markup(&format!(
            "<span size='large'><b>{}</b></span>",
            glib::markup_escape_text(&d.model)
        ));
        self.disk_meta_lbl.set_text(&format!(
            "Device: {}   •   Capacity: {}   •   Type: {}   •   Removable: {}   •   {} partition(s)",
            d.dev_path,
            format_bytes(d.size),
            d.kind.to_uppercase(),
            if d.removable { "Yes" } else { "No" },
            d.partitions.len()
        ));

        for (i, p) in d.partitions.iter().enumerate() {
            let fs_disp = if p.fstype.is_empty() {
                "Unformatted"
            } else {
                &p.fstype
            };
            let lbl_disp = if p.label.is_empty() { "—" } else { &p.label };
            let mnt_disp = if p.mountpoint.is_empty() {
                "Not mounted"
            } else {
                &p.mountpoint
            };
            let sz_s = format_bytes(p.size);
            self.part_store.insert_with_values(
                None,
                &[
                    (0, &p.dev_path),
                    (1, &lbl_disp),
                    (2, &fs_disp),
                    (3, &sz_s),
                    (4, &mnt_disp),
                    (5, &p.uuid),
                    (6, &(i as u32)),
                ],
            );
        }
        if !d.partitions.is_empty() && self.selected_part.borrow().is_none() {
            *self.selected_part.borrow_mut() = Some(0);
            if let Some(first_iter) = self.part_store.iter_first() {
                self.part_tree.selection().select_iter(&first_iter);
            }
        }
        self.sync_action_sensitivity();
        self.part_bar.queue_draw();
        self.status_lbl.set_text(&format!(
            "Loaded {} drives via lsblk",
            self.disks.borrow().len()
        ));
    }

    fn sync_action_sensitivity(&self) {
        if let Some(p) = self.current_part() {
            let mounted = !p.mountpoint.is_empty();
            self.btn_mount.set_sensitive(!mounted);
            self.btn_unmount.set_sensitive(mounted);
        } else {
            self.btn_mount.set_sensitive(false);
            self.btn_unmount.set_sensitive(false);
        }
    }

    fn mount_selected(self: &Rc<Self>) {
        let Some(p) = self.current_part() else {
            self.win.show_toast("Select a partition first", 2000);
            return;
        };
        self.status_lbl
            .set_text(&format!("Mounting {}…", p.dev_path));
        let st = self.clone();
        run_bg_cmd(
            "udisksctl".into(),
            vec!["mount".into(), "-b".into(), p.dev_path.clone()],
            move |ok, out| {
                let msg = if ok {
                    if out.is_empty() {
                        "Mounted partition".to_string()
                    } else {
                        out
                    }
                } else {
                    format!("Mount failed: {out}")
                };
                st.win.show_toast(&msg, 3500);
                st.reload_disks();
            },
        );
    }

    fn unmount_selected(self: &Rc<Self>) {
        let Some(p) = self.current_part() else {
            self.win.show_toast("Select a partition first", 2000);
            return;
        };
        if p.mountpoint == "/" {
            self.win.show_toast("Cannot unmount active root filesystem (/)", 3000);
            return;
        }
        self.status_lbl
            .set_text(&format!("Unmounting {}…", p.dev_path));
        let st = self.clone();
        run_bg_cmd(
            "udisksctl".into(),
            vec!["unmount".into(), "-b".into(), p.dev_path.clone()],
            move |ok, out| {
                let msg = if ok {
                    "Unmounted partition".to_string()
                } else {
                    format!("Unmount failed: {out}")
                };
                st.win.show_toast(&msg, 3500);
                st.reload_disks();
            },
        );
    }

    fn mount_iso_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Mount ISO Image"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Mount ISO", gtk::ResponseType::Accept),
            ],
        );
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Disk Images (*.iso, *.img)"));
        filter.add_pattern("*.iso");
        filter.add_pattern("*.ISO");
        filter.add_pattern("*.img");
        dlg.add_filter(filter);

        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(path) = dlg.filename() {
                let pstr = path.to_string_lossy().to_string();
                self.status_lbl.set_text(&format!("Mounting ISO {pstr}…"));
                let st = self.clone();
                run_bg_cmd(
                    "udisksctl".into(),
                    vec!["loop-setup".into(), "-f".into(), pstr],
                    move |ok, out| {
                        let msg = if ok {
                            if out.is_empty() {
                                "ISO attached".to_string()
                            } else {
                                out
                            }
                        } else {
                            format!("Mount ISO failed: {out}")
                        };
                        st.win.show_toast(&msg, 3500);
                        st.reload_disks();
                    },
                );
            }
        }
        dlg.close();
    }

    fn format_selected_dialog(self: &Rc<Self>) {
        let Some(p) = self.current_part() else {
            self.win.show_toast("Select a partition first", 2000);
            return;
        };
        if p.mountpoint == "/" || p.mountpoint == "/boot" || p.mountpoint == "/boot/efi" {
            self.win.show_toast(
                "Refusing to format active system partition!",
                3500,
            );
            return;
        }

        let dlg = gtk::Dialog::with_buttons(
            Some(&format!("Format Partition — {}", p.dev_path)),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Format (Erases Data)", gtk::ResponseType::Accept),
            ],
        );
        let area = dlg.content_area();
        area.set_border_width(14);
        area.set_spacing(8);

        let warn = gtk::Label::new(Some(&format!(
            "WARNING: Formatting {} ({}) permanently erases all data on this partition.",
            p.dev_path,
            format_bytes(p.size)
        )));
        warn.set_line_wrap(true);
        area.pack_start(&warn, false, false, 4);

        let fs_combo = gtk::ComboBoxText::new();
        for fs in ["ext4", "exfat", "ntfs", "fat32", "btrfs"] {
            fs_combo.append(Some(fs), fs);
        }
        fs_combo.set_active(Some(0));
        area.pack_start(&gtk::Label::new(Some("Filesystem:")), false, false, 0);
        area.pack_start(&fs_combo, false, false, 0);

        let lbl_entry = gtk::Entry::new();
        lbl_entry.set_placeholder_text(Some("Optional Volume Label"));
        lbl_entry.set_text(&p.label);
        area.pack_start(&gtk::Label::new(Some("Volume Label:")), false, false, 0);
        area.pack_start(&lbl_entry, false, false, 0);
        dlg.show_all();

        if dlg.run() == gtk::ResponseType::Accept {
            let fs_kind = fs_combo
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "ext4".into());
            let label = lbl_entry.text().trim().to_string();
            let dev = p.dev_path.clone();

            let mut args: Vec<String> = match fs_kind.as_str() {
                "ext4" => vec!["mkfs.ext4".into(), "-F".into()],
                "exfat" => vec!["mkfs.exfat".into()],
                "ntfs" => vec!["mkfs.ntfs".into(), "-Q".into(), "-F".into()],
                "fat32" => vec!["mkfs.vfat".into(), "-F".into(), "32".into()],
                "btrfs" => vec!["mkfs.btrfs".into(), "-f".into()],
                _ => vec!["mkfs.ext4".into(), "-F".into()],
            };
            if !label.is_empty() {
                match fs_kind.as_str() {
                    "fat32" => {
                        args.push("-n".into());
                        args.push(label);
                    }
                    "exfat" => {
                        args.push("-n".into());
                        args.push(label);
                    }
                    _ => {
                        args.push("-L".into());
                        args.push(label);
                    }
                }
            }
            args.push(dev.clone());
            self.status_lbl
                .set_text(&format!("Formatting {dev} as {fs_kind}…"));
            let st = self.clone();
            run_bg_cmd("pkexec".into(), args, move |ok, out| {
                let msg = if ok {
                    "Partition formatted successfully".to_string()
                } else {
                    format!("Format failed: {out}")
                };
                st.win.show_toast(&msg, 4000);
                st.reload_disks();
            });
        }
        dlg.close();
    }

    fn resize_selected_dialog(self: &Rc<Self>) {
        let (Some(d), Some(p)) = (self.current_disk(), self.current_part()) else {
            self.win.show_toast("Select a partition first", 2000);
            return;
        };
        let Some(pnum) = p.part_num else {
            self.win
                .show_toast("Whole-disk device cannot be resized with parted", 2800);
            return;
        };
        let dlg = gtk::Dialog::with_buttons(
            Some(&format!("Resize Partition — {}", p.dev_path)),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Resize", gtk::ResponseType::Accept),
            ],
        );
        let area = dlg.content_area();
        area.set_border_width(14);
        area.set_spacing(8);
        area.pack_start(
            &gtk::Label::new(Some(&format!(
                "Current size: {}. Enter new partition end position (e.g. 50GB, 100%, 20480MB):",
                format_bytes(p.size)
            ))),
            false,
            false,
            2,
        );
        let end_entry = gtk::Entry::new();
        end_entry.set_text("100%");
        area.pack_start(&end_entry, false, false, 4);
        dlg.show_all();

        if dlg.run() == gtk::ResponseType::Accept {
            let new_end = end_entry.text().trim().to_string();
            if !new_end.is_empty() {
                self.status_lbl
                    .set_text(&format!("Resizing {} to {}…", p.dev_path, new_end));
                let st = self.clone();
                run_bg_cmd(
                    "pkexec".into(),
                    vec![
                        "parted".into(),
                        "-s".into(),
                        d.dev_path.clone(),
                        "resizepart".into(),
                        pnum.to_string(),
                        new_end,
                    ],
                    move |ok, out| {
                        let msg = if ok {
                            "Partition resized".to_string()
                        } else {
                            format!("Resize failed: {out}")
                        };
                        st.win.show_toast(&msg, 4000);
                        st.reload_disks();
                    },
                );
            }
        }
        dlg.close();
    }

    fn delete_selected_dialog(self: &Rc<Self>) {
        let (Some(d), Some(p)) = (self.current_disk(), self.current_part()) else {
            self.win.show_toast("Select a partition first", 2000);
            return;
        };
        if p.mountpoint == "/" || p.mountpoint == "/boot" || p.mountpoint == "/boot/efi" {
            self.win
                .show_toast("Refusing to delete active system partition!", 3500);
            return;
        }
        let Some(pnum) = p.part_num else {
            self.win
                .show_toast("Cannot delete whole-disk entry", 2500);
            return;
        };
        let dlg = gtk::MessageDialog::new(
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::OkCancel,
            &format!(
                "Delete partition {} ({}) from {}?\nThis action cannot be undone.",
                p.dev_path,
                format_bytes(p.size),
                d.dev_path
            ),
        );
        if dlg.run() == gtk::ResponseType::Ok {
            self.status_lbl
                .set_text(&format!("Deleting {}…", p.dev_path));
            let st = self.clone();
            run_bg_cmd(
                "pkexec".into(),
                vec![
                    "parted".into(),
                    "-s".into(),
                    d.dev_path.clone(),
                    "rm".into(),
                    pnum.to_string(),
                ],
                move |ok, out| {
                    let msg = if ok {
                        "Partition deleted".to_string()
                    } else {
                        format!("Delete failed: {out}")
                    };
                    st.win.show_toast(&msg, 4000);
                    st.reload_disks();
                },
            );
        }
        dlg.close();
    }

    fn show_smart_info(self: &Rc<Self>) {
        let Some(d) = self.current_disk() else {
            return;
        };
        self.status_lbl
            .set_text(&format!("Querying SMART data for {}…", d.dev_path));
        let dev = d.dev_path.clone();
        let st = self.clone();
        run_bg_cmd(
            "pkexec".into(),
            vec!["smartctl".into(), "-i".into(), "-H".into(), "-A".into(), dev.clone()],
            move |_ok, out| {
                st.status_lbl.set_text("Ready");
                let text = if out.is_empty() {
                    "SMART info unavailable (ensure smartmontools is installed and drive supports SMART).".to_string()
                } else {
                    out.lines().take(36).collect::<Vec<_>>().join("\n")
                };
                show_mua_dialog(
                    &st.win.window,
                    &st.win.chameleon,
                    &format!("SMART Health — {dev}"),
                    &text,
                );
            },
        );
    }

    fn popup_part_menu(self: &Rc<Self>, ev: &gdk::EventButton) {
        let st1 = self.clone();
        let st2 = self.clone();
        let st3 = self.clone();
        let st4 = self.clone();
        let st5 = self.clone();
        let menu = build_context_menu(vec![
            Some(("Mount Partition".into(), Box::new(move || st1.mount_selected()))),
            Some(("Unmount Partition".into(), Box::new(move || st2.unmount_selected()))),
            None,
            Some(("Format Partition…".into(), Box::new(move || st3.format_selected_dialog()))),
            Some(("Resize Partition…".into(), Box::new(move || st4.resize_selected_dialog()))),
            Some(("Delete Partition…".into(), Box::new(move || st5.delete_selected_dialog()))),
        ]);
        menu.popup_at_pointer(Some(ev));
        *self.active_menu.borrow_mut() = Some(menu);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Disks");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Disks", 1080, 680, 10.0));
        win.set_icon_name("drive-harddisk");

        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);

        // Left Sidebar: Physical Drives
        let side_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        side_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        side_sc.set_size_request(260, -1);
        let side_wrap = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side_wrap.style_context().add_class("mua-sidebar");
        side_wrap.set_border_width(10);
        side_wrap.pack_start(
            &mua_section_header("Drives & Media", Some("drive-harddisk-symbolic")),
            false,
            false,
            4,
        );
        let sidebar_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        side_wrap.pack_start(&sidebar_box, true, true, 0);
        side_sc.add(&side_wrap);
        body.pack_start(&side_sc, false, false, 0);

        // Right Pane
        let right = gtk::Box::new(gtk::Orientation::Vertical, 10);
        right.set_border_width(14);

        let hdr_card = MuaGlassCard::new(6);
        let disk_title_lbl = gtk::Label::new(Some("Loading drives…"));
        disk_title_lbl.set_xalign(0.0);
        let disk_meta_lbl = gtk::Label::new(None);
        disk_meta_lbl.set_xalign(0.0);
        disk_meta_lbl.style_context().add_class("mua-dim");
        hdr_card.widget.pack_start(&disk_title_lbl, false, false, 0);
        hdr_card.widget.pack_start(&disk_meta_lbl, false, false, 0);
        right.pack_start(&hdr_card.widget, false, false, 0);

        // Visual Cairo Partition Layout Bar
        let bar_card = MuaGlassCard::new(6);
        bar_card.widget.pack_start(
            &mua_section_header("Partition Layout", Some("drive-multidisk-symbolic")),
            false,
            false,
            0,
        );
        let part_bar = gtk::DrawingArea::new();
        part_bar.set_size_request(-1, 86);
        part_bar.add_events(gdk::EventMask::BUTTON_PRESS_MASK);
        bar_card.widget.pack_start(&part_bar, false, false, 2);
        right.pack_start(&bar_card.widget, false, false, 0);

        // Action Toolbar
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let btn_mount = gtk::Button::with_label("Mount");
        btn_mount.style_context().add_class("mua-btn");
        btn_mount.style_context().add_class("mua-btn-accent");
        let btn_unmount = gtk::Button::with_label("Unmount");
        btn_unmount.style_context().add_class("mua-btn");
        let btn_format = gtk::Button::with_label("Format…");
        btn_format.style_context().add_class("mua-btn");
        let btn_resize = gtk::Button::with_label("Resize…");
        btn_resize.style_context().add_class("mua-btn");
        let btn_delete = gtk::Button::with_label("Delete");
        btn_delete.style_context().add_class("mua-btn");
        let btn_smart = gtk::Button::with_label("SMART Info");
        btn_smart.style_context().add_class("mua-btn");

        actions.pack_start(&btn_mount, false, false, 0);
        actions.pack_start(&btn_unmount, false, false, 0);
        actions.pack_start(&btn_format, false, false, 0);
        actions.pack_start(&btn_resize, false, false, 0);
        actions.pack_start(&btn_delete, false, false, 0);
        actions.pack_end(&btn_smart, false, false, 0);
        right.pack_start(&actions, false, false, 0);

        // Partition Table
        let part_store = gtk::ListStore::new(&[
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            u32::static_type(),
        ]);
        let part_tree = gtk::TreeView::with_model(&part_store);
        for (title, col_id, expand, width) in [
            ("Device", 0, false, 115),
            ("Label", 1, false, 110),
            ("Filesystem", 2, false, 95),
            ("Size", 3, false, 90),
            ("Mount Point", 4, true, 160),
            ("UUID", 5, false, 140),
        ] {
            let col = gtk::TreeViewColumn::new();
            col.set_title(title);
            col.set_expand(expand);
            col.set_min_width(width);
            col.set_resizable(true);
            let cell = gtk::CellRendererText::new();
            cell.set_ellipsize(pango::EllipsizeMode::End);
            TreeViewColumnExt::pack_start(&col, &cell, true);
            TreeViewColumnExt::add_attribute(&col, &cell, "text", col_id);
            part_tree.append_column(&col);
        }
        let table_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        table_sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        table_sc.add(&part_tree);
        right.pack_start(&table_sc, true, true, 0);

        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        right.pack_end(&status_lbl, false, false, 0);

        body.pack_start(&right, true, true, 0);
        win.content_area.pack_start(&body, true, true, 0);

        // Header right controls
        let btn_iso = gtk::Button::with_label("+ Mount ISO");
        btn_iso.style_context().add_class("mua-btn");
        let btn_ref = gtk::Button::with_label("↻ Refresh");
        btn_ref.style_context().add_class("mua-icon-btn");
        win.header_right.pack_end(&btn_iso, false, false, 4);
        win.header_right.pack_end(&btn_ref, false, false, 2);

        let state = Rc::new(DisksState {
            win: win.clone(),
            disks: RefCell::new(Vec::new()),
            selected_disk: Cell::new(0),
            selected_part: RefCell::new(None),
            bar_rects: RefCell::new(Vec::new()),
            active_menu: RefCell::new(None),
            sidebar_box,
            disk_title_lbl,
            disk_meta_lbl,
            part_bar: part_bar.clone(),
            part_store,
            part_tree: part_tree.clone(),
            status_lbl,
            btn_mount: btn_mount.clone(),
            btn_unmount: btn_unmount.clone(),
        });

        // Cairo Partition Layout Bar draw & click
        {
            let st = state.clone();
            part_bar.connect_draw(move |w, cr| {
                let a = w.allocation();
                let width = a.width() as f64;
                let height = a.height() as f64;
                let mut rects = Vec::new();

                rounded_rect_path(cr, 1.0, 4.0, width - 2.0, height - 8.0, 8.0);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.34);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
                cr.set_line_width(1.0);
                let _ = cr.stroke();

                if let Some(d) = st.current_disk() {
                    if d.partitions.is_empty() {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.65);
                        cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                        cr.set_font_size(13.0);
                        cr.move_to(16.0, height / 2.0 + 4.0);
                        let _ = cr.show_text("Unallocated / No partitions detected on this device");
                    } else {
                        let total_sz = d
                            .size
                            .max(d.partitions.iter().map(|p| p.size).sum::<u64>())
                            .max(1) as f64;
                        let sel = *st.selected_part.borrow();
                        let pad = 6.0;
                        let usable_w = (width - pad * 2.0).max(20.0);
                        let mut x = pad;
                        for (i, p) in d.partitions.iter().enumerate() {
                            let frac = (p.size as f64 / total_sz).clamp(0.05, 1.0);
                            let mut seg_w = (usable_w * frac).max(46.0);
                            if x + seg_w > width - pad {
                                seg_w = (width - pad - x).max(16.0);
                            }
                            let (r, g, b) = fs_color(&p.fstype, i);
                            rounded_rect_path(cr, x + 1.5, 10.0, (seg_w - 3.0).max(4.0), height - 20.0, 6.0);
                            let is_sel = sel == Some(i);
                            cr.set_source_rgba(r, g, b, if is_sel { 0.86 } else { 0.54 });
                            let _ = cr.fill_preserve();
                            cr.set_source_rgba(1.0, 1.0, 1.0, if is_sel { 0.96 } else { 0.28 });
                            cr.set_line_width(if is_sel { 2.2 } else { 1.0 });
                            let _ = cr.stroke();

                            if seg_w > 54.0 {
                                let _ = cr.save();
                                cr.rectangle(x + 4.0, 10.0, seg_w - 8.0, height - 20.0);
                                cr.clip();
                                cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
                                cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                                cr.set_font_size(11.5);
                                cr.move_to(x + 8.0, 32.0);
                                let _ = cr.show_text(&p.name);
                                cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                                cr.set_font_size(10.5);
                                cr.move_to(x + 8.0, 49.0);
                                let fs_txt = if p.fstype.is_empty() { "raw" } else { &p.fstype };
                                let _ = cr.show_text(&format!("{fs_txt} • {}", format_bytes(p.size)));
                                let _ = cr.restore();
                            }
                            rects.push((x, x + seg_w, i));
                            x += seg_w;
                            if x >= width - pad - 4.0 {
                                break;
                            }
                        }
                    }
                }
                *st.bar_rects.borrow_mut() = rects;
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            part_bar.connect_button_press_event(move |_, ev| {
                let (x, _) = ev.position();
                let hit = st
                    .bar_rects
                    .borrow()
                    .iter()
                    .find(|(x1, x2, _)| x >= *x1 && x <= *x2)
                    .map(|(_, _, idx)| *idx);
                if let Some(idx) = hit {
                    *st.selected_part.borrow_mut() = Some(idx);
                    let path = gtk::TreePath::from_string(&idx.to_string());
                    st.part_tree.selection().select_path(&path);
                    st.sync_action_sensitivity();
                    st.part_bar.queue_draw();
                }
                glib::Propagation::Proceed
            });
        }

        // Sync TreeView selection with Cairo bar
        {
            let st = state.clone();
            part_tree.selection().connect_changed(move |sel| {
                if let Some((model, iter)) = sel.selected() {
                    if let Ok(idx) = model.value(&iter, 6).get::<u32>() {
                        *st.selected_part.borrow_mut() = Some(idx as usize);
                        st.sync_action_sensitivity();
                        st.part_bar.queue_draw();
                    }
                }
            });
        }
        {
            let st = state.clone();
            part_tree.connect_button_press_event(move |tv, ev| {
                if ev.button() == 3 {
                    let (x, y) = ev.position();
                    if let Some((Some(tp), _, _, _)) = tv.path_at_pos(x as i32, y as i32) {
                        tv.selection().select_path(&tp);
                        st.popup_part_menu(ev);
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            });
        }

        // Wire buttons
        {
            let st = state.clone();
            btn_ref.connect_clicked(move |_| st.reload_disks());
        }
        {
            let st = state.clone();
            btn_iso.connect_clicked(move |_| st.mount_iso_dialog());
        }
        {
            let st = state.clone();
            btn_mount.connect_clicked(move |_| st.mount_selected());
        }
        {
            let st = state.clone();
            btn_unmount.connect_clicked(move |_| st.unmount_selected());
        }
        {
            let st = state.clone();
            btn_format.connect_clicked(move |_| st.format_selected_dialog());
        }
        {
            let st = state.clone();
            btn_resize.connect_clicked(move |_| st.resize_selected_dialog());
        }
        {
            let st = state.clone();
            btn_delete.connect_clicked(move |_| st.delete_selected_dialog());
        }
        {
            let st = state.clone();
            btn_smart.connect_clicked(move |_| st.show_smart_info());
        }

        // Global Menu: _Disk, _Partition, _View, _Help
        {
            let st_iso = state.clone();
            let st_sm = state.clone();
            let st_rf = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Disk",
                vec![
                    MuaMenuItem::action("Mount _ISO Image…", "mount-iso", Some("<Ctrl>o"), move || {
                        st_iso.mount_iso_dialog();
                    }),
                    MuaMenuItem::action("_SMART Health Info…", "smart-info", Some("<Ctrl>i"), move || {
                        st_sm.show_smart_info();
                    }),
                    MuaMenuItem::action("_Refresh Disks", "refresh-disks", Some("F5"), move || {
                        st_rf.reload_disks();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );

            let st_m = state.clone();
            let st_u = state.clone();
            let st_f = state.clone();
            let st_r = state.clone();
            let st_d = state.clone();
            win.add_menu(
                gtk_app,
                "_Partition",
                vec![
                    MuaMenuItem::action("_Mount", "mount", None, move || st_m.mount_selected()),
                    MuaMenuItem::action("_Unmount", "unmount", None, move || st_u.unmount_selected()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Format Partition…", "format", None, move || st_f.format_selected_dialog()),
                    MuaMenuItem::action("_Resize Partition…", "resize", None, move || st_r.resize_selected_dialog()),
                    MuaMenuItem::action("_Delete Partition…", "delete", None, move || st_d.delete_selected_dialog()),
                ],
            );

            let st_vr = state.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![MuaMenuItem::action("_Refresh", "view-refresh", Some("<Ctrl>r"), move || {
                    st_vr.reload_disks();
                })],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Disks", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Disks (Unity 7.8 Rust MUA)",
                        "Native Rust Disk & Partition Manager with live lsblk inspection, interactive Cairo partition map, udisksctl mount/ISO support, parted/mkfs tools, and SMART diagnostics.",
                    );
                })],
            );
        }

        win.show_all();
        state.reload_disks();
    })
}
