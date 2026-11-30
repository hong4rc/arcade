//! The buffers: every copy is kept under a name, the newest first, and these commands list, show,
//! set, delete and paste them (`list-buffers`, `show-buffer`, `set-buffer`, `delete-buffer`,
//! `paste-buffer`), and the list of buffers (`buffer.list`) chooses one to paste.

use super::*;
use crate::clipboard::sample;
use crate::picker::{Item, Picker, PickerKind};

/// How much of a buffer a line of the list shows.
const SAMPLE_CHARS: usize = 50;

impl Server {
    /// One line for each buffer, the newest first: its name, its size in bytes and the start of
    /// its text, with a tab between them.
    pub(super) fn buffer_lines(&self) -> String {
        self.clipboard
            .all()
            .iter()
            .map(|b| {
                format!(
                    "{}\t{}\t{}\n",
                    b.name,
                    b.text.len(),
                    sample(&b.text, SAMPLE_CHARS)
                )
            })
            .collect()
    }

    /// Make the list of buffers, with the line `selected` chosen. Nothing to list is an error.
    pub(super) fn open_buffers(&mut self, session_id: u64, selected: usize) -> Result<(), String> {
        let items: Vec<Item> = self
            .clipboard
            .all()
            .iter()
            .enumerate()
            .map(|(id, b)| {
                let detail = format!("{} bytes  {}", b.text.len(), sample(&b.text, SAMPLE_CHARS));
                Item::new(id, b.name.clone(), detail.clone(), false).also_found_by(&b.text)
            })
            .collect();
        let Some(session) = self.sessions.get_mut(&session_id) else {
            return Err("no such session".to_string());
        };
        session.relayout = true;
        session.chrome_dirty = true;
        if items.is_empty() {
            session.picker = None;
            return Err("no buffer: nothing has been copied yet".to_string());
        }
        session.picker = Some(Picker::new(PickerKind::Buffers, "Buffers", items, selected));
        Ok(())
    }

    /// Delete in the list of buffers: the chosen buffer goes and the list is shown again.
    pub(super) fn delete_from_list(&mut self, session_id: u64, name: &str, selected: usize) {
        let _ = self.clipboard.delete(Some(name));
        if let Err(message) = self.open_buffers(session_id, selected) {
            self.set_message(session_id, &message);
        }
    }

    /// Copy the chosen buffer out to the clipboard the way the settings say, as it is, without
    /// making another buffer, and close the list.
    pub(super) fn copy_out_from_list(&mut self, session_id: u64, name: &str) {
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.picker = None;
            session.relayout = true;
            session.chrome_dirty = true;
        }
        let Ok(text) = self.clipboard.get(Some(name)).map(|b| b.text.clone()) else {
            return;
        };
        let sent = self.clipboard.send(&text, &self.config.clipboard);
        let client = self.sessions.get(&session_id).and_then(|s| s.client);
        if let (Some(bytes), Some(client)) = (sent.osc52, client) {
            self.send_output(client, &bytes);
        }
        self.set_message(session_id, &sent.message);
    }

    /// Type a buffer into a pane. Without `bracketed`, a line break is typed as a Return, as a
    /// person's Enter would be; with it, the text goes as it is and inside the brackets of a
    /// paste when the program in the pane asked for them.
    pub(super) fn paste_named(
        &mut self,
        pane_id: u64,
        name: Option<&str>,
        bracketed: bool,
        raw: bool,
    ) -> Result<String, String> {
        let text = self.clipboard.get(name)?.text.clone();
        let pane = self.panes.get(&pane_id).ok_or("no such pane")?;
        if pane.dead {
            return Err(format!(
                "the program of pane {pane_id} ended: nothing can be pasted into it"
            ));
        }
        if bracketed {
            self.send_paste_to_pane(pane_id, text.as_bytes());
        } else {
            let typed = if raw { text } else { text.replace('\n', "\r") };
            self.typed_into(pane_id);
            self.write_to_pane(pane_id, typed.as_bytes());
        }
        Ok(String::new())
    }

    /// The commands that work on the buffers, named as the `script.` requests of the client.
    pub(super) fn buffer_script(
        &mut self,
        name: &str,
        f: &std::collections::HashMap<&str, &str>,
        words: &[String],
        pane: impl FnOnce(&Server) -> Result<u64, String>,
    ) -> Result<String, String> {
        let buffer = f.get("buffer").copied();
        match name {
            "script.list-buffers" => Ok(self.buffer_lines()),
            "script.show-buffer" => Ok(self.clipboard.get(buffer)?.text.clone()),
            "script.set-buffer" => {
                let [text] = words else {
                    return Err("set-buffer needs one text".to_string());
                };
                let text = match (f.contains_key("append"), buffer) {
                    (true, name) => {
                        let mut kept = self.clipboard.get(name)?.text.clone();
                        kept.push_str(text);
                        kept
                    }
                    (false, _) => text.clone(),
                };
                self.clipboard.add(text, buffer).map(|_| String::new())
            }
            "script.delete-buffer" => self.clipboard.delete(buffer).map(|_| String::new()),
            "script.paste-buffer" => {
                let pane_id = pane(self)?;
                let text = self.paste_named(
                    pane_id,
                    buffer,
                    f.contains_key("bracketed"),
                    f.contains_key("raw"),
                );
                if f.contains_key("delete") && text.is_ok() {
                    let _ = self.clipboard.delete(buffer);
                }
                text
            }
            other => Err(format!("unknown command: {other}")),
        }
    }
}
