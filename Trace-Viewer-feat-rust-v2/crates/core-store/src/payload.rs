use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use core_model::PayloadPointer;
use rusqlite::{Connection, OpenFlags};

use crate::db::StoreError;

const MAX_PAYLOAD_BYTES: usize = 256 * 1024;

/// Zero-copy on-demand raw payload reader.
/// Reads directly from the original JSONL file via `(byte_offset, byte_len)`,
/// or fetches a single row read-only from `traces.db` if `external_ref` is set.
pub fn read_raw_payload(ptr: &PayloadPointer) -> Result<String, StoreError> {
    if let Some(ext) = &ptr.external_ref {
        if let Some(rest) = ext.strip_prefix("traces_db_event:") {
            if let Ok(row_id) = rest.parse::<i64>() {
                return read_traces_db_event(&ptr.source_path, row_id);
            }
        }
    }

    let path = Path::new(&ptr.source_path);
    if !path.is_file() {
        return Err(StoreError::PayloadMissing(ptr.source_path.clone()));
    }
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(ptr.byte_offset))?;
    let to_read = (ptr.byte_len as usize).min(MAX_PAYLOAD_BYTES);
    let mut buf = vec![0u8; to_read];
    let n = file.read(&mut buf)?;
    buf.truncate(n);
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    if (ptr.byte_len as usize) > MAX_PAYLOAD_BYTES {
        text.push_str("\n... [原文件单条记录超过 256KB，已截断展示]");
    }
    Ok(text)
}

fn read_traces_db_event(db_path: &str, row_id: i64) -> Result<String, StoreError> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let raw: String = conn.query_row(
        "SELECT event_json FROM events WHERE id = ?1",
        [row_id],
        |r| r.get(0),
    )?;
    if raw.len() > MAX_PAYLOAD_BYTES {
        let mut end = MAX_PAYLOAD_BYTES;
        while !raw.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        Ok(format!(
            "{}\n... [原始事件超过 256KB，已截断展示]",
            &raw[..end]
        ))
    } else {
        Ok(raw)
    }
}
