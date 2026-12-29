//! The attributes of a library. It has the built-in ones, which nobody can change, and its own.

use super::nullable;
use super::valid_name;
use crate::attr::{Attr, ListFormat, NodeKind, is_builtin};
use crate::context::{Ctx, Permission};
use crate::db::LibReadTxn;
use crate::error::{Error, Result};
use crate::model::LibraryId;
use crate::repo;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// What it takes to show what's in a library. The rest of the API returns values as they are.
#[derive(Debug, Serialize, ToSchema)]
pub struct LibraryConfig {
    /// The built-in ones first, in the order to show them.
    pub attrs: Vec<AttrInfo>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AttrInfo {
    #[serde(flatten)]
    pub attr: Attr,
    /// Built in to the app, so that it can't be changed.
    pub builtin: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AttrDetail {
    #[serde(flatten)]
    pub info: AttrInfo,
    /// How many tags and values have been said with it.
    pub uses: i64,
}

impl From<Attr> for AttrInfo {
    fn from(attr: Attr) -> Self {
        Self {
            builtin: is_builtin(&attr.slug),
            attr,
        }
    }
}

pub async fn config(library: LibraryId, ctx: &Ctx) -> Result<LibraryConfig> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    let attrs = repo::attr::all(&txn, ctx).await?;
    Ok(LibraryConfig {
        attrs: attrs.0.into_iter().map(AttrInfo::from).collect(),
    })
}

pub async fn get(library: LibraryId, slug: &str, ctx: &Ctx) -> Result<AttrDetail> {
    ctx.require_permission(&[Permission::Read]).await?;
    let txn = ctx.read_library(library).await?;
    Ok(AttrDetail {
        info: find(slug, &txn, ctx).await?.into(),
        uses: repo::tagging::count_with(slug, &txn, ctx).await?,
    })
}

pub async fn create(library: LibraryId, mut attr: Attr, ctx: &mut Ctx) -> Result<AttrInfo> {
    ctx.require_permission(&[Permission::Write]).await?;
    attr.name = valid_name(&attr.name)?;
    let (txn, ctx) = ctx.write_library(library).await?;
    if repo::attr::all(&txn, ctx).await?.get(&attr.slug).is_some() {
        return Err(Error::AttrTaken);
    }
    repo::attr::save(&attr, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(slug = %attr.slug, "created an attribute");
    Ok(attr.into())
}

/// Everything but its slug and its kind, which can't change.
#[derive(Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateAttr {
    pub name: Option<String>,
    pub applies_to: Option<Vec<NodeKind>>,
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<Vec<String>>)]
    pub tag_kinds: Option<Option<Vec<String>>>,
    pub single: Option<bool>,
    pub searchable: Option<bool>,
    pub inheritable: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<String>)]
    pub display_format: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<String>)]
    pub url_format: Option<Option<String>>,
    #[serde(default, deserialize_with = "nullable")]
    #[schema(value_type = Option<ListFormat>)]
    pub list_format: Option<Option<ListFormat>>,
}

pub async fn update(
    library: LibraryId,
    slug: &str,
    input: UpdateAttr,
    ctx: &mut Ctx,
) -> Result<AttrInfo> {
    ctx.require_permission(&[Permission::Write]).await?;
    let (txn, ctx) = ctx.write_library(library).await?;
    let old = find_own(slug, &txn, ctx).await?;
    let attr = Attr {
        name: valid_name(&input.name.unwrap_or(old.name))?,
        applies_to: input.applies_to.unwrap_or(old.applies_to),
        tag_kinds: input.tag_kinds.unwrap_or(old.tag_kinds),
        single: input.single.unwrap_or(old.single),
        searchable: input.searchable.unwrap_or(old.searchable),
        inheritable: input.inheritable.unwrap_or(old.inheritable),
        display_format: input.display_format.unwrap_or(old.display_format),
        url_format: input.url_format.unwrap_or(old.url_format),
        list_format: input.list_format.unwrap_or(old.list_format),
        slug: old.slug,
        kind: old.kind,
    };
    repo::attr::save(&attr, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(slug = %attr.slug, "changed an attribute");
    Ok(attr.into())
}

/// Deletes one, and everything said with it.
pub async fn delete(library: LibraryId, slug: &str, ctx: &mut Ctx) -> Result<()> {
    ctx.require_permission(&[Permission::Write]).await?;
    let (txn, ctx) = ctx.write_library(library).await?;
    find_own(slug, &txn, ctx).await?;
    repo::attr::delete(slug, &txn, ctx).await?;
    txn.commit().await?;
    tracing::info!(slug, "deleted an attribute");
    Ok(())
}

async fn find(slug: &str, txn: &LibReadTxn, ctx: &Ctx) -> Result<Attr> {
    let mut all = repo::attr::all(txn, ctx).await?.0.into_iter();
    all.find(|attr| attr.slug == slug)
        .ok_or(Error::NotFound("attribute"))
}

async fn find_own(slug: &str, txn: &LibReadTxn, ctx: &Ctx) -> Result<Attr> {
    let attr = find(slug, txn, ctx).await?;
    if is_builtin(slug) {
        return Err(Error::Invalid("Built-in attributes can't be changed"));
    }
    Ok(attr)
}
