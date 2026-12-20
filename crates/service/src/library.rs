use rusqlite::{Connection, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct Card {
    pub(super) id: String,
    pub(super) project: String,
    pub(super) tags: Vec<String>,
    pub(super) favorite: bool,
    pub(super) sleeping: bool,
    pub(super) kinds: Vec<String>,
    pub(super) count: usize,
    pub(super) search: String,
}

// Rows for each project are contiguous. Only one component's evidence is decoded at a time.
pub(super) fn cards(db: &Connection, root: &str) -> Result<Vec<Card>> {
    let mut query = db.prepare(
        "SELECT p.id,p.directory,p.tags,p.favorite,EXISTS(SELECT 1 FROM sleeping WHERE project=p.id),
                c.directory,c.evidence
         FROM projects p JOIN components c ON c.project_id=p.id
         WHERE p.workspace=?1 ORDER BY p.favorite DESC,p.directory,c.directory",
    )?;
    let mut rows = query.query([root])?;
    let mut cards: Vec<Card> = vec![];
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if cards.last().is_none_or(|p| p.id != id) {
            cards.push(Card {
                id,
                project: row.get(1)?,
                tags: serde_json::from_str(&row.get::<_, String>(2)?)
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
                favorite: row.get(3)?,
                sleeping: row.get(4)?,
                kinds: vec![],
                count: 0,
                search: String::new(),
            });
        }
        let card = cards.last_mut().unwrap();
        card.count += 1;
        let dir: String = row.get(5)?;
        let evidence: BTreeMap<String, Vec<String>> =
            serde_json::from_str(&row.get::<_, String>(6)?)
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
        if dir != card.project || dir == "." {
            card.search.push_str(&dir);
            card.search.push('\n');
        }
        for (kind, files) in evidence {
            if !card.kinds.contains(&kind) {
                card.kinds.push(kind);
            }
            for file in files {
                card.search.push_str(&file);
                card.search.push('\n');
            }
        }
    }
    Ok(cards)
}

pub fn summaries(db: &Connection, root: &str) -> Result<Value> {
    let cards = cards(db, root)?;
    let tray:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM automation WHERE workspace=? AND json_extract(settings,'$.mode')='tray')",[root],|r|r.get(0))?;
    Ok(json!({"projects":cards,"trayWorker":tray}))
}

pub fn groups(db: &Connection, root: &str) -> Result<Value> {
    let mut stmt = db.prepare("SELECT c.directory,p.directory FROM projects p JOIN components c ON c.project_id=p.id WHERE p.workspace=?")?;
    let groups = stmt
        .query_map([root], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"groups":groups}))
}
