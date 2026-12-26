//! The attributes of a library: the built-in ones, and its own, which are all that its table has.

use super::tagging;
use crate::attr::{Attr, AttrKind, Attrs, builtin, is_builtin};
use crate::context::Ctx;
use crate::db::{LibReadTxn, LibWriteTxn};
use crate::error::{Error, Result};
use crate::model::TAG_KINDS;
use derepo::sqlite::rusqlite::Row;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The built-in ones, and then the library's own, with the oldest first.
pub async fn all(txn: &LibReadTxn, _ctx: &Ctx) -> Result<Attrs> {
    let own = txn.call(|conn| {
        let mut query = conn.prepare_cached("SELECT * FROM attr ORDER BY rowid")?;
        let own: anyhow::Result<Vec<_>> = query.query_and_then([], from_row)?.collect();
        own
    });
    let mut all = builtin();
    all.extend(own.await?);
    Ok(Attrs(all))
}

fn from_row(row: &Row) -> anyhow::Result<Attr> {
    fn json<T: DeserializeOwned>(row: &Row, column: &str) -> anyhow::Result<Option<T>> {
        let json: Option<String> = row.get(column)?;
        Ok(json.map(|json| serde_json::from_str(&json)).transpose()?)
    }
    Ok(Attr {
        slug: row.get("slug")?,
        name: row.get("name")?,
        kind: serde_json::from_value(row.get::<_, String>("kind")?.into())?,
        applies_to: json(row, "applies_to")?.unwrap_or_default(),
        tag_kinds: json(row, "tag_kinds")?,
        single: row.get("single")?,
        searchable: row.get("searchable")?,
        inheritable: row.get("inheritable")?,
        display_format: row.get("display_format")?,
        url_format: row.get("url_format")?,
        list_format: json(row, "list_format")?,
    })
}

/// Whether it makes sense, and what's already said with it still would.
pub async fn validate(attr: &Attr, txn: &LibReadTxn, _ctx: &Ctx) -> Result<()> {
    let invalid = |why| Err(Error::Invalid(why));
    if is_builtin(&attr.slug) {
        return invalid("Only built-in attributes have a slug without an underscore in front");
    }
    let mut rest = attr.slug[1..].chars();
    if !rest.next().is_some_and(|c| c.is_ascii_lowercase())
        || !rest.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return invalid(
            "A slug is an underscore and a letter, and then letters, digits or underscores, all lowercase",
        );
    }
    if attr.name.trim().is_empty() {
        return invalid("The name can't be empty");
    }
    if attr.applies_to.is_empty() {
        return invalid("An attribute has to apply to something");
    }
    let tag = attr.kind == AttrKind::Tag;
    if let Some(kinds) = &attr.tag_kinds {
        if !tag {
            return invalid("Only an attribute that takes tags can say which kinds");
        }
        if kinds.is_empty() || kinds.iter().any(|kind| !TAG_KINDS.contains(&kind.as_str())) {
            return invalid("There's no such kind of tag");
        }
    }
    if tag && (attr.display_format.is_some() || attr.url_format.is_some()) {
        return invalid("Only values have a format or a link, not tags");
    }
    let list = attr.list_format.as_ref().map(|list| &list.format);
    let formats = [attr.display_format.as_ref(), attr.url_format.as_ref(), list];
    if formats.into_iter().flatten().any(|f| !f.contains("{}")) {
        return invalid("A format needs a {}, where the value goes");
    }
    if let Some(url) = &attr.url_format
        && !url.starts_with("https://")
        && !url.starts_with("http://")
    {
        return invalid("A link has to start with https:// or http://");
    }

    let on: Vec<_> = attr.applies_to.iter().map(|on| on.prefix()).collect();
    let params = (
        attr.slug.clone(),
        serde_json::json!(on).to_string(),
        to_json(attr.tag_kinds.as_ref())?,
        attr.single,
    );
    let misfit = txn.call(move |conn| {
        conn.query_row(
            "SELECT EXISTS (
               SELECT 1 FROM tagging g LEFT JOIN tag t ON t.id = g.tag_id
                WHERE g.attr = ?1
                  AND (substr(g.node_id, 1, 3) NOT IN (SELECT value FROM json_each(?2))
                    OR ?3 IS NOT NULL
                       AND coalesce(t.kind, '') NOT IN (SELECT value FROM json_each(?3))))
             OR ?4 AND EXISTS (
               SELECT 1 FROM tagging WHERE attr = ?1 GROUP BY node_id HAVING count(*) > 1)",
            params,
            |row| row.get(0),
        )
    });
    if misfit.await? {
        return invalid("Some of what's already said with this attribute wouldn't be allowed");
    }
    Ok(())
}

fn to_json(value: Option<&impl Serialize>) -> anyhow::Result<Option<String>> {
    Ok(value.map(serde_json::to_string).transpose()?)
}

/// Creates or changes one. Its slug and its kind have to stay the same.
pub async fn save(attr: &Attr, txn: &LibWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    validate(attr, txn, ctx).await?;
    let kind = serde_json::to_value(attr.kind).map_err(anyhow::Error::from)?;
    let params = (
        attr.slug.clone(),
        attr.name.clone(),
        kind.as_str().map(String::from),
        to_json(Some(&attr.applies_to))?,
        to_json(attr.tag_kinds.as_ref())?,
        attr.single,
        attr.searchable,
        attr.inheritable,
        attr.display_format.clone(),
        attr.url_format.clone(),
        to_json(attr.list_format.as_ref())?,
    );
    let sql = "INSERT INTO attr (slug, name, kind, applies_to, tag_kinds, single, searchable,
                                 inheritable, display_format, url_format, list_format)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT (slug) DO UPDATE SET
                 name = excluded.name, applies_to = excluded.applies_to,
                 tag_kinds = excluded.tag_kinds, single = excluded.single,
                 searchable = excluded.searchable, inheritable = excluded.inheritable,
                 display_format = excluded.display_format,
                 url_format = excluded.url_format, list_format = excluded.list_format";
    txn.call(move |conn| conn.execute(sql, params)).await?;
    Ok(())
}

/// Deletes one, and everything said with it.
pub async fn delete(slug: &str, txn: &LibWriteTxn<'_>, ctx: &Ctx) -> Result<()> {
    tagging::delete_with(slug, txn, ctx).await?;
    let slug = slug.to_string();
    txn.call(move |conn| conn.execute("DELETE FROM attr WHERE slug = ?", [slug]))
        .await?;
    Ok(())
}
