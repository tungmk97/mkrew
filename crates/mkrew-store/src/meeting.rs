//! Meetings, their segments and project keywords (ADR 0132).

use mkrew_protocol::{
    Glossary, Meeting, MeetingDetail, MeetingSource, MeetingState, Segment, SegmentKind, Term,
};
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Row, params};
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt, parse_ulid};

/// `unicode_lower(text)`: SQLite's own `lower` and `LIKE` fold ASCII only.
pub(crate) fn register_functions(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "unicode_lower",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(ctx.get_raw(0).as_str_or_null()?.map(str::to_lowercase)),
    )
}

const COLUMNS: &str = "id, project_id, title, started_at, ended_at, state";

type RawMeeting = (String, String, String, i64, Option<i64>, String);

fn raw(row: &Row<'_>) -> rusqlite::Result<RawMeeting> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

fn into_meeting((id, project, title, started_at, ended_at, state): RawMeeting) -> Result<Meeting> {
    Ok(Meeting {
        id: parse_ulid("meeting.id", id)?,
        project_id: parse_ulid("meeting.project_id", project)?,
        title,
        started_at,
        ended_at,
        state: match state.as_str() {
            "live" => MeetingState::Live,
            "ended" => MeetingState::Ended,
            "interrupted" => MeetingState::Interrupted,
            other => return Err(corrupt("meeting.state", other.into())),
        },
    })
}

fn state_text(state: MeetingState) -> &'static str {
    match state {
        MeetingState::Live => "live",
        MeetingState::Ended => "ended",
        MeetingState::Interrupted => "interrupted",
    }
}

fn kind_text(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Speech => "speech",
        SegmentKind::Gap => "gap",
        SegmentKind::SpeakersReset => "speakers_reset",
    }
}

fn source_text(source: MeetingSource) -> &'static str {
    match source {
        MeetingSource::Client => "client",
        MeetingSource::Me => "me",
    }
}

impl Store {
    /// `recording` is where the audio of the meeting is saved.
    pub fn add_meeting(&self, m: &Meeting, recording: Option<&str>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meeting (id, project_id, title, started_at, ended_at, state, recording)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                m.id.to_string(),
                m.project_id.to_string(),
                m.title,
                m.started_at,
                m.ended_at,
                state_text(m.state),
                recording
            ],
        )?;
        Ok(())
    }

    pub fn meeting(&self, id: Ulid) -> Result<Meeting> {
        let sql = format!("SELECT {COLUMNS} FROM meeting WHERE id = ?1");
        let found = self
            .conn
            .query_row(&sql, [id.to_string()], raw)
            .optional()?;
        into_meeting(found.ok_or(StoreError::MeetingNotFound(id))?)
    }

    /// Newest first; `query` is plain text looked for, ignoring case, in the title, notes,
    /// summary, text and translation.
    // ponytail: this scans every segment of the workspace; add FTS5 if the search gets slow.
    pub fn meetings(&self, project: Ulid, query: Option<&str>) -> Result<Vec<Meeting>> {
        let needle = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_lowercase);
        let sql = format!(
            "SELECT {COLUMNS} FROM meeting m
             WHERE project_id = ?1 AND (?2 IS NULL
                OR instr(unicode_lower(title), ?2) > 0 OR instr(unicode_lower(notes), ?2) > 0
                OR instr(unicode_lower(summary), ?2) > 0
                OR EXISTS (SELECT 1 FROM meeting_segment s WHERE s.meeting_id = m.id
                    AND (instr(unicode_lower(s.text), ?2) > 0
                        OR instr(unicode_lower(s.translation), ?2) > 0)))
             ORDER BY started_at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![project.to_string(), needle], raw)?;
        rows.map(|row| into_meeting(row?)).collect()
    }

    pub fn meeting_detail(&self, id: Ulid) -> Result<MeetingDetail> {
        let meeting = self.meeting(id)?;
        let key = id.to_string();
        let (notes, summary, recording) = self.conn.query_row(
            "SELECT notes, summary, recording FROM meeting WHERE id = ?1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut stmt = self.conn.prepare(
            "SELECT seq, kind, source, speaker, start_ms, end_ms, text, translation
             FROM meeting_segment WHERE meeting_id = ?1 ORDER BY start_ms, seq",
        )?;
        let rows = stmt.query_map([&key], |r| {
            Ok((
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                Segment {
                    seq: r.get(0)?,
                    kind: SegmentKind::Speech,
                    source: MeetingSource::Client,
                    speaker: r.get(3)?,
                    start_ms: r.get(4)?,
                    end_ms: r.get(5)?,
                    text: r.get(6)?,
                    translation: r.get(7)?,
                },
            ))
        })?;
        let mut segments = Vec::new();
        for row in rows {
            let (kind, source, mut segment) = row?;
            segment.kind = match kind.as_str() {
                "speech" => SegmentKind::Speech,
                "gap" => SegmentKind::Gap,
                "speakers_reset" => SegmentKind::SpeakersReset,
                other => return Err(corrupt("meeting_segment.kind", other.into())),
            };
            segment.source = match source.as_str() {
                "client" => MeetingSource::Client,
                "me" => MeetingSource::Me,
                other => return Err(corrupt("meeting_segment.source", other.into())),
            };
            segments.push(segment);
        }
        Ok(MeetingDetail {
            meeting,
            notes,
            segments,
            summary,
            summarizing: false,
            recording,
        })
    }

    pub fn set_meeting_summary(&self, id: Ulid, summary: &str) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE meeting SET summary = ?2 WHERE id = ?1",
            params![id.to_string(), summary],
        )?;
        if changed == 0 {
            return Err(StoreError::MeetingNotFound(id));
        }
        Ok(())
    }

    pub fn meeting_recording(&self, id: Ulid) -> Result<Option<String>> {
        let found = (self.conn)
            .query_row(
                "SELECT recording FROM meeting WHERE id = ?1",
                [id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        found.ok_or(StoreError::MeetingNotFound(id))
    }

    /// Adds rows. For an existing `seq` only the end time, text and translation are updated.
    pub fn save_segments(&self, id: Ulid, segments: &[Segment]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO meeting_segment
                   (meeting_id, seq, kind, source, speaker, start_ms, end_ms, text, translation)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (meeting_id, seq) DO UPDATE SET
                   end_ms = excluded.end_ms, text = excluded.text,
                   translation = excluded.translation",
            )?;
            for s in segments {
                stmt.execute(params![
                    id.to_string(),
                    s.seq,
                    kind_text(s.kind),
                    source_text(s.source),
                    s.speaker,
                    s.start_ms,
                    s.end_ms,
                    s.text,
                    s.translation
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// `None` leaves a field as it is.
    pub fn set_meeting_info(
        &self,
        id: Ulid,
        title: Option<&str>,
        notes: Option<&str>,
    ) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE meeting SET title = COALESCE(?2, title), notes = COALESCE(?3, notes)
             WHERE id = ?1",
            params![id.to_string(), title, notes],
        )?;
        if changed == 0 {
            return Err(StoreError::MeetingNotFound(id));
        }
        Ok(())
    }

    /// Ends a live meeting; one already ended or interrupted is returned unchanged.
    pub fn end_meeting(&self, id: Ulid, at: i64) -> Result<Meeting> {
        self.conn.execute(
            "UPDATE meeting SET state = 'ended', ended_at = ?2 WHERE id = ?1 AND state = 'live'",
            params![id.to_string(), at],
        )?;
        self.meeting(id)
    }

    /// At daemon start: meetings a previous run left live end at their last segment.
    pub fn interrupt_live_meetings(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE meeting SET state = 'interrupted',
               ended_at = started_at + COALESCE(
                 (SELECT MAX(end_ms) FROM meeting_segment WHERE meeting_id = meeting.id), 0)
             WHERE state = 'live'",
            [],
        )?)
    }

    pub fn remove_meeting(&self, id: Ulid) -> Result<()> {
        if self.meeting(id)?.state == MeetingState::Live {
            return Err(StoreError::MeetingLive(id));
        }
        // The segments go with it (ON DELETE CASCADE).
        (self.conn).execute("DELETE FROM meeting WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    pub fn glossary(&self, project: Ulid) -> Result<Glossary> {
        let key = project.to_string();
        let description = (self.conn)
            .query_row(
                "SELECT description FROM glossary WHERE project_id = ?1",
                [&key],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_default();
        let mut stmt = self.conn.prepare(
            "SELECT source, target FROM glossary_term WHERE project_id = ?1 ORDER BY position",
        )?;
        let terms = stmt
            .query_map([&key], |r| {
                Ok(Term {
                    source: r.get(0)?,
                    target: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Glossary { description, terms })
    }

    pub fn save_glossary(&self, project: Ulid, glossary: &Glossary) -> Result<()> {
        let key = project.to_string();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO glossary (project_id, description) VALUES (?1, ?2)
             ON CONFLICT (project_id) DO UPDATE SET description = excluded.description",
            params![key, glossary.description],
        )?;
        tx.execute("DELETE FROM glossary_term WHERE project_id = ?1", [&key])?;
        for (position, term) in glossary.terms.iter().enumerate() {
            tx.execute(
                "INSERT INTO glossary_term (project_id, position, source, target)
                 VALUES (?1, ?2, ?3, ?4)",
                params![key, position as i64, term.source, term.target],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}
