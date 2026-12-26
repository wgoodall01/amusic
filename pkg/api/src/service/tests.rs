use super::api_key::{self, CreateApiKey};
use super::attr::{self, UpdateAttr};
use super::comp::{self, CompFilter};
use super::config::{self, SetConfig};
use super::library::{
    self, CreateLibrary, ForkLibrary, LibraryInfo, ReplaceLibrary, UpdateLibrary,
};
use super::password_reset;
use super::player::{self, UpdatePlayer};
use super::rec::{self, RecFilter};
use super::release::{self, ReleaseFilter};
use super::session;
use super::tag::{self, TagFilter, TagUseOn};
use super::user::{self, CreateUser, FirstTimeSetup, SetPassword, UpdateUser};
use crate::app::App;
use crate::attr::{Attr, AttrKind, ListFormat, NodeKind};
use crate::context::{Client, Ctx, Permission, Principal};
use crate::db::{AppReadTxn, LibReadTxn};
use crate::error::Error;
use crate::libraries::LibraryProblem;
use crate::model::{ApiKeyId, CompId, LibraryId, PermissionSet, SessionId, TagId, Tagging, UserId};
use crate::page::PageRef;
use crate::player::{Action, Seen};
use crate::repo;
use crate::repo::tagging::{self, NewTagging};
use crate::sonos::fake::House;
use derepo::sqlite::rusqlite::types::Value;
use serde_json::json;

const NONE: PermissionSet = PermissionSet {
    admin: false,
    read: false,
    write: false,
    play: false,
};
const READ: PermissionSet = PermissionSet { read: true, ..NONE };

fn bob(permission: PermissionSet) -> CreateUser {
    CreateUser {
        name: "Bob".into(),
        email: "bob@example.com".into(),
        password: Some("correct horse".into()),
        permission,
    }
}

fn first_page() -> PageRef {
    PageRef {
        limit: 50,
        cursor: None,
    }
}

macro_rules! fails {
    ($error:pat, $($result:expr),+ $(,)?) => {$(
        let result = $result.await;
        assert!(matches!(result, Err($error)), "{:?}", result.err());
    )+};
}

#[tokio::test]
async fn permissions_are_checked() {
    use Permission::*;
    let (app, _dir) = App::test().await;
    let user = Principal::User(UserId::new());

    let ctx = Ctx::test_as(&app, user, READ);
    assert!(ctx.has_permission(&[]).await);
    assert!(ctx.has_permission(&[Read]).await);
    assert!(!ctx.has_permission(&[Read, Write]).await);
    assert!(ctx.require_permission(&[Read]).await.is_ok());
    // It says which one is missing
    fails!(
        Error::Forbidden(Write),
        ctx.require_permission(&[Read, Write])
    );

    // Admin implies the rest, even if a row in the database doesn't say so
    let ctx = Ctx::test_as(
        &app,
        user,
        PermissionSet {
            admin: true,
            ..NONE
        },
    );
    assert!(ctx.has_permission(&[Admin, Read, Write, Play]).await);
}

#[tokio::test]
async fn only_admins_manage_users() {
    let (app, _dir) = App::test().await;
    let bob_id = user::create(bob(READ), &mut Ctx::test(&app))
        .await
        .unwrap()
        .user
        .id;
    let everything_else = PermissionSet {
        admin: false,
        ..PermissionSet::ADMIN
    };
    // Not even themselves
    let mut ctx = Ctx::test_as(&app, Principal::User(bob_id), everything_else);
    fails!(
        Error::Forbidden(Permission::Admin),
        user::search("".into(), first_page(), &ctx)
    );
    fails!(Error::Forbidden(Permission::Admin), user::get(bob_id, &ctx));
    fails!(
        Error::Forbidden(Permission::Admin),
        user::create(bob(READ), &mut ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        user::update(bob_id, UpdateUser::default(), &mut ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        user::delete(bob_id, &mut ctx)
    );
}

#[tokio::test]
async fn a_refused_change_leaves_nothing_behind() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let bob_id = user::create(bob(PermissionSet::ADMIN), &mut ctx)
        .await
        .unwrap()
        .user
        .id;
    let demote = || UpdateUser {
        name: Some("Robert".into()),
        permission: Some(NONE),
        ..Default::default()
    };
    fails!(
        Error::LastAdmin,
        user::update(bob_id, demote(), &mut ctx),
        user::delete(bob_id, &mut ctx)
    );
    fails!(Error::EmailTaken, user::create(bob(NONE), &mut ctx));

    let all = user::search("".into(), first_page(), &ctx)
        .await
        .unwrap()
        .records;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].user.name, "Bob");
    assert_eq!(all[0].permission, PermissionSet::ADMIN);
}

async fn is_saved(id: ApiKeyId, txn: &AppReadTxn, ctx: &Ctx) -> bool {
    let saved = repo::permission::get_many(vec![id.to_string()], txn, ctx).await;
    !saved.unwrap().is_empty()
}

#[tokio::test]
async fn a_transaction_without_a_commit_is_undone() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let id = ApiKeyId::new();
    for commit in [false, true] {
        let (txn, inner) = ctx.write_app().await.unwrap();
        repo::permission::save(id, READ, &txn, inner).await.unwrap();
        // It can read what it wrote
        assert!(is_saved(id, &txn, inner).await);
        if commit {
            txn.commit().await.unwrap();
        } else {
            drop(txn);
        }
        let txn = ctx.read_app().await.unwrap();
        assert_eq!(is_saved(id, &txn, &ctx).await, commit);
    }
}

#[tokio::test]
async fn reads_dont_wait() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let id = ApiKeyId::new();
    let (write, ctx) = ctx.write_app().await.unwrap();
    repo::permission::save(id, READ, &write, ctx).await.unwrap();

    // More than we keep connections for, inside a write, and each inside the others
    let mut reads = Vec::new();
    for _ in 0..10 {
        let read = ctx.read_app().await.unwrap();
        assert!(!is_saved(id, &read, ctx).await);
        reads.push(read);
    }
    write.commit().await.unwrap();
    // Those that have begun don't change
    assert!(!is_saved(id, &reads[0], ctx).await);
    drop(reads);
    assert!(is_saved(id, &ctx.read_app().await.unwrap(), ctx).await);
}

#[tokio::test]
async fn writes_take_turns() {
    let (app, _dir) = App::test().await;
    let (mut one, mut two) = (Ctx::test(&app), Ctx::test(&app));
    let (txn, _) = one.write_app().await.unwrap();
    // Not forever
    let error = two.write_app().await.err().unwrap().to_string();
    assert!(error.contains("Waited too long"), "{error}");

    let (second, ()) = tokio::join!(two.write_app(), async { drop(txn) });
    second.unwrap().0.commit().await.unwrap();
    // The one that gave up isn't in the way
    one.write_app().await.unwrap();
}

#[tokio::test]
async fn a_read_cant_write() {
    let (app, _dir) = App::test().await;
    let txn = Ctx::test(&app).read_app().await.unwrap();
    // The types forbid it in a repo. This goes around them
    let error = txn.call(|conn| conn.execute("DELETE FROM user", [])).await;
    assert!(error.unwrap_err().to_string().contains("readonly"));
}

#[tokio::test]
async fn only_admins_manage_everything_else() {
    let (app, _dir) = App::test().await;
    let everything_else = PermissionSet {
        admin: false,
        ..PermissionSet::ADMIN
    };
    let id = UserId::new();
    let mut ctx = Ctx::test_as(&app, Principal::User(id), everything_else);
    let key = CreateApiKey {
        name: "key".into(),
        owner: Some(id),
        permission: READ,
    };
    let password = SetPassword {
        password: "correct horse".into(),
        end_sessions: true,
    };
    let value = SetConfig { value: 1.into() };
    // Not even their own, except through what's for that
    fails!(
        Error::Forbidden(Permission::Admin),
        api_key::create(key, &mut ctx),
        user::set_password(id, password, &mut ctx),
        user::remove_password(id, true, &mut ctx),
        password_reset::create(id, &mut ctx),
        session::end(id, SessionId::new(), &mut ctx),
        session::end_all(id, &mut ctx),
        config::set("session.expiry_ms".into(), value, &mut ctx),
        config::reset("session.expiry_ms".into(), &mut ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        api_key::search("".into(), first_page(), &ctx),
        api_key::get(ApiKeyId::new(), &ctx)
    );
    fails!(Error::Forbidden(Permission::Admin), session::list(id, &ctx));
    fails!(Error::Forbidden(Permission::Admin), config::list(&ctx));
    assert!(session::list_mine(&ctx).await.unwrap().is_empty());
}

#[tokio::test]
async fn first_time_setup_is_only_the_first_time() {
    let (app, _dir) = App::test().await;
    let ada = || FirstTimeSetup {
        name: "Ada".into(),
        email: "ada@example.com".into(),
        password: "correct horse".into(),
    };
    // Any user will do, not only an admin
    user::create(bob(NONE), &mut Ctx::test(&app)).await.unwrap();
    assert!(!user::needs_first_time_setup(&app).await.unwrap());
    fails!(
        Error::AlreadySetUp,
        user::first_time_setup(ada(), Client::default(), &app)
    );
}

async fn new_library(name: &str, ctx: &mut Ctx) -> LibraryId {
    let input = CreateLibrary { name: name.into() };
    library::create(input, ctx).await.unwrap().id
}

async fn fork(id: LibraryId, ctx: &mut Ctx) -> LibraryId {
    let input = ForkLibrary {
        name: "Fork".into(),
    };
    library::fork(id, input, ctx).await.unwrap().id
}

async fn all_libraries(ctx: &Ctx) -> Vec<LibraryInfo> {
    let found = library::search("".into(), first_page(), ctx).await;
    found.unwrap().records
}

/// Adds a composition, without anything that would come with it.
async fn add_comp(library: LibraryId, name: &str, ctx: &mut Ctx) {
    let (txn, _) = ctx.write_library(library).await.unwrap();
    let sql = "INSERT INTO comp(id, name) VALUES ('cmp_' || ?1, ?1)";
    let name = name.to_string();
    txn.call(move |conn| conn.execute(sql, [name]))
        .await
        .unwrap();
    txn.commit().await.unwrap();
}

async fn comps_in(txn: &LibReadTxn) -> String {
    let sql = "SELECT coalesce(group_concat(name, ' ' ORDER BY name), '') FROM comp";
    let names = txn.call(move |conn| conn.query_row(sql, [], |row| row.get(0)));
    names.await.unwrap()
}

async fn comps(library: LibraryId, ctx: &Ctx) -> String {
    comps_in(&ctx.read_library(library).await.unwrap()).await
}

#[tokio::test]
async fn a_fork_is_independent() {
    let (app, dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let main = new_library(" Main ", &mut ctx).await;
    add_comp(main, "a", &mut ctx).await; // Still in the -wal file
    let copy = fork(main, &mut ctx).await;
    add_comp(main, "b", &mut ctx).await;
    add_comp(copy, "c", &mut ctx).await;
    assert_eq!(comps(main, &ctx).await, "a b");
    assert_eq!(comps(copy, &ctx).await, "a c");

    let all = all_libraries(&ctx).await;
    assert_eq!([all[0].id, all[1].id], [copy, main]);
    let (copy, main_info) = (all[0].library.as_ref(), all[1].library.as_ref());
    assert_eq!(copy.unwrap().forked_from, Some(main));
    assert_eq!(main_info.unwrap().name, "Main");
    assert_eq!(main_info.unwrap().forked_from, None);

    // No drafts are left, and it's all there after a restart
    let files = std::fs::read_dir(dir.path().join("app/library")).unwrap();
    let mut files = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    assert!(files.all(|name| name.starts_with("lib_")));
    let app = App::new(app.args.clone()).await.unwrap();
    assert_eq!(comps(main, &Ctx::test(&app)).await, "a b");
}

#[tokio::test]
async fn replacing_keeps_the_id_and_the_name() {
    let (app, dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let main = new_library("Main", &mut ctx).await;
    add_comp(main, "a", &mut ctx).await;
    let copy = fork(main, &mut ctx).await;
    add_comp(main, "old", &mut ctx).await;
    add_comp(copy, "new", &mut ctx).await;

    let with = |source| ReplaceLibrary { source };
    let nowhere = LibraryId::new();
    fails!(
        Error::Invalid(_),
        library::replace_with(main, with(main), &mut ctx)
    );
    fails!(
        Error::NotFound(_),
        library::replace_with(main, with(nowhere), &mut ctx),
        library::replace_with(nowhere, with(main), &mut ctx)
    );
    assert_eq!(comps(main, &ctx).await, "a old");

    let before = library::get(main, &ctx).await.unwrap().library;
    let reading = ctx.read_library(main).await.unwrap();
    assert_eq!(comps_in(&reading).await, "a old");
    let after = library::replace_with(main, with(copy), &mut ctx).await;
    assert_eq!(after.unwrap().library, before);
    assert_eq!(comps(main, &ctx).await, "a new");
    // One that had begun carries on
    assert_eq!(comps_in(&reading).await, "a old");
    drop(reading);
    // They're separate
    add_comp(main, "z", &mut ctx).await;
    assert_eq!(comps(copy, &ctx).await, "a new");

    // Moving the old one back from the trash undoes it
    let file = format!("{main}.db");
    let folder = dir.path().join("app/library");
    let trash = std::fs::read_dir(folder.join(".trash")).unwrap();
    let trash: Vec<_> = trash.map(|dir| dir.unwrap().path()).collect();
    library::delete(main, &mut ctx).await.unwrap();
    fails!(Error::NotFound(_), library::get(main, &ctx));
    for name in [file.clone(), format!("{file}-wal")] {
        let _ = std::fs::rename(trash[0].join(&name), folder.join(&name));
    }
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(comps(main, &ctx).await, "a old");
}

#[tokio::test]
async fn a_bad_library_doesnt_spoil_the_others() {
    use LibraryProblem::*;
    let (app, dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let folder = dir.path().join("app/library");
    let good = new_library("Good", &mut ctx).await;
    add_comp(good, "a", &mut ctx).await;

    let ids: Vec<_> = (0..6).map(|_| LibraryId::new()).collect();
    let file = |i: usize| folder.join(format!("{}.db", ids[i]));
    let make = |i: usize, sql: &str| {
        let conn = derepo::sqlite::rusqlite::Connection::open(file(i)).unwrap();
        conn.execute_batch(sql).unwrap();
    };
    std::fs::write(file(0), "not a database at all, whatever its name says").unwrap();
    std::fs::write(file(1), "").unwrap();
    make(2, "CREATE TABLE cat (name TEXT)");
    make(3, "PRAGMA application_id = 0x616D7502");
    make(
        4,
        "PRAGMA application_id = 0x616D7501; PRAGMA user_version = 99",
    );
    // Says that it's ready, but has nothing in it
    make(
        5,
        "PRAGMA application_id = 0x616D7501; PRAGMA user_version = 1",
    );
    // These aren't named after a library
    std::fs::write(folder.join("notes.txt"), "").unwrap();
    let shouting = LibraryId::new().to_string().to_uppercase();
    std::fs::write(folder.join(format!("{shouting}.db")), "").unwrap();
    library::refresh(&mut ctx).await.unwrap();

    let all = all_libraries(&ctx).await;
    assert_eq!(all.len(), 7);
    let expected = [Damaged, NotALibrary, NotALibrary, Newer, Newer, Damaged];
    for (id, problem) in ids.iter().zip(expected) {
        let info = all.iter().find(|info| info.id == *id).unwrap();
        assert_eq!(info.problem, Some(problem));
        assert!(info.library.is_none());
    }
    // It isn't ours, so it's untouched
    let cats = std::fs::read(file(2)).unwrap();
    assert!(!cats.windows(4).any(|bytes| bytes == b"amu\x01"));

    assert_eq!(comps(good, &ctx).await, "a");
    fails!(
        Error::BadLibrary(Damaged),
        ctx.read_library(ids[0]),
        library::fork(ids[0], ForkLibrary { name: "x".into() }, &mut ctx)
    );

    // Two ways to be rid of it
    let source = ReplaceLibrary { source: good };
    let repaired = library::replace_with(ids[0], source, &mut ctx).await;
    assert_eq!(repaired.unwrap().library.unwrap().name, "Good");
    assert_eq!(comps(ids[0], &ctx).await, "a");
    library::delete(ids[1], &mut ctx).await.unwrap();
    assert_eq!(all_libraries(&ctx).await.len(), 6);
}

#[tokio::test]
async fn one_library_is_the_favorite() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let a = new_library("A", &mut ctx).await;
    let b = new_library("B", &mut ctx).await;
    let favorites = async |ctx: &Ctx| {
        let all = all_libraries(ctx).await.into_iter();
        all.filter(|l| l.favorite).map(|l| l.id).collect::<Vec<_>>()
    };
    let set = |favorite| UpdateLibrary {
        favorite: Some(favorite),
        ..Default::default()
    };
    assert_eq!(favorites(&ctx).await, []);
    library::update(a, set(true), &mut ctx).await.unwrap();
    assert_eq!(favorites(&ctx).await, [a]);
    let info = library::update(b, set(true), &mut ctx).await.unwrap();
    assert!(info.favorite);
    assert_eq!(favorites(&ctx).await, [b]);

    // Only the favorite can stop being it
    library::update(a, set(false), &mut ctx).await.unwrap();
    library::update(b, Default::default(), &mut ctx)
        .await
        .unwrap();
    assert_eq!(favorites(&ctx).await, [b]);
    library::update(b, set(false), &mut ctx).await.unwrap();
    assert_eq!(favorites(&ctx).await, []);

    library::update(b, set(true), &mut ctx).await.unwrap();
    library::delete(b, &mut ctx).await.unwrap();
    assert_eq!(favorites(&ctx).await, []);
    fails!(Error::NotFound(_), library::update(b, set(true), &mut ctx));
}

#[tokio::test]
async fn only_admins_manage_libraries() {
    let (app, _dir) = App::test().await;
    let id = new_library("Main", &mut Ctx::test(&app)).await;
    let user = Principal::User(UserId::new());
    let name = || "x".to_string();

    let everything_else = PermissionSet {
        admin: false,
        ..PermissionSet::ADMIN
    };
    let mut ctx = Ctx::test_as(&app, user, everything_else);
    assert_eq!(all_libraries(&ctx).await.len(), 1);
    fails!(
        Error::Forbidden(Permission::Admin),
        library::create(CreateLibrary { name: name() }, &mut ctx),
        library::fork(id, ForkLibrary { name: name() }, &mut ctx),
        library::replace_with(id, ReplaceLibrary { source: id }, &mut ctx),
        library::update(id, Default::default(), &mut ctx)
    );
    fails!(
        Error::Forbidden(Permission::Admin),
        library::delete(id, &mut ctx),
        library::refresh(&mut ctx)
    );

    let ctx = Ctx::test_as(&app, user, NONE);
    fails!(Error::Forbidden(Permission::Read), library::get(id, &ctx));
    fails!(
        Error::Forbidden(Permission::Read),
        library::search("".into(), first_page(), &ctx)
    );
}

#[tokio::test]
async fn permissions_go_with_whose_they_are() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let count = async |ctx: &Ctx| {
        let txn = ctx.read_app().await.unwrap();
        let sql = "SELECT count(*) FROM permission";
        let count = txn.call(move |conn| conn.query_row(sql, [], |row| row.get::<_, i64>(0)));
        count.await.unwrap()
    };
    // Deleting a user needs another admin
    let admin = CreateUser {
        email: "ada@example.com".into(),
        ..bob(PermissionSet::ADMIN)
    };
    user::create(admin, &mut ctx).await.unwrap();
    let before = count(&ctx).await;
    let bob = user::create(bob(READ), &mut ctx).await.unwrap().user.id;
    let key = |owner| CreateApiKey {
        name: "Key".into(),
        owner,
        permission: READ,
    };
    let first = api_key::create(key(Some(bob)), &mut ctx).await.unwrap();
    api_key::create(key(Some(bob)), &mut ctx).await.unwrap();
    assert_eq!(count(&ctx).await, before + 3);
    api_key::delete(first.api_key.id, &mut ctx).await.unwrap();
    assert_eq!(count(&ctx).await, before + 2);
    user::delete(bob, &mut ctx).await.unwrap();
    assert_eq!(count(&ctx).await, before);
}

#[tokio::test]
async fn tags_are_said_once_and_as_narrowly_as_possible() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let (txn, ctx) = ctx.write_library(library).await.unwrap();
    let (symphony, classical, live) = (nth("tag", 2), nth("tag", 3), nth("tag", 5));
    let say =
        async |tag: TagId| tagging::add(said("cmp", 5, None, Some(tag), None), &txn, ctx).await;
    // The narrower one replaces the broader, and rules it out
    say(classical).await.unwrap();
    say(symphony).await.unwrap();
    fails!(Error::Invalid(_), say(classical), say(symphony));
    say(live).await.unwrap();
    let comp: CompId = nth("cmp", 5);
    let all = tagging::of(&[comp], &txn, ctx).await.unwrap();
    let names: Vec<_> = all[&comp]
        .iter()
        .map(|t| &t.tag.as_ref().unwrap().name)
        .collect();
    assert_eq!(names, ["symphony", "live"]);

    // Nothing can lead back to itself
    fails!(
        Error::Invalid(_),
        repo::tag::add_implies(live, live, &txn, ctx),
        repo::tag::add_implies(classical, symphony, &txn, ctx),
    );
    repo::tag::add_implies(classical, live, &txn, ctx)
        .await
        .unwrap();
    fails!(Error::Invalid(_), say(live));
}

fn said(
    node: &str,
    n: u8,
    attr: Option<&str>,
    tag_id: Option<TagId>,
    value: Option<Value>,
) -> NewTagging {
    NewTagging {
        node_id: format!("{node}_{ZEROS}{n}"),
        attr: attr.map(String::from),
        tag_id,
        value,
        note: None,
    }
}

#[tokio::test]
async fn an_attr_says_what_it_takes() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let (txn, ctx) = ctx.write_library(library).await.unwrap();
    let text = |text: &str| Some(Value::Text(text.into()));
    let (person, genre) = (Some(nth("tag", 1)), Some(nth("tag", 3)));
    for good in [
        said("cmp", 5, Some("composer"), person, None),
        said("cmp", 5, Some("_nickname"), None, text("Little")),
        said("cmp", 5, Some("_nickname"), None, text("Big")),
        said("cmp", 5, Some("_composed"), None, text("1970-03")),
        said("trk", 1, Some("eid_mb_recording"), None, text("x")),
        said("tag", 1, Some("_born"), None, text("1841-09-08")),
    ] {
        tagging::add(good, &txn, ctx).await.unwrap();
    }
    for bad in [
        said("cmp", 5, None, None, text("x")),
        said("cmp", 5, Some("composer"), None, None),
        said("cmp", 9, None, genre, None),
        said("rec", 1, Some("composer"), person, None),
        said("cmp", 4, Some("composer"), genre, None),
        said("cmp", 4, Some("composer"), None, text("x")),
        said("cmp", 5, Some("_nickname"), None, text("Big")),
        said("cmp", 5, Some("_composed"), None, text("1971")),
        said("cmp", 4, Some("_composed"), None, text("1970-13")),
        said("cmp", 4, Some("_composed"), None, text("1970-3-1")),
        said("cmp", 4, Some("_nickname"), None, Some(Value::Integer(1))),
    ] {
        let why = format!("{bad:?}");
        let result = tagging::add(bad, &txn, ctx).await;
        assert!(matches!(result, Err(Error::Invalid(_))), "{why} {result:?}");
    }
    let unknown = said("cmp", 5, Some("_nope"), None, text("x"));
    fails!(
        Error::NotFound("attribute"),
        tagging::add(unknown, &txn, ctx)
    );
}

#[tokio::test]
async fn attrs_are_built_in_or_the_librarys_own() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let slugs = async |ctx: &Ctx| {
        let attrs = attr::config(library, ctx).await.unwrap().attrs.into_iter();
        let slugs = attrs.map(|info| (info.attr.slug, info.builtin));
        slugs.collect::<Vec<_>>()
    };
    let all = slugs(&ctx).await;
    assert_eq!(all[0], ("composer".into(), true));
    assert!(all.contains(&("_conductor".into(), false)));
    assert!(
        all.iter()
            .all(|(slug, builtin)| *builtin != slug.starts_with('_'))
    );

    let mood = Attr {
        slug: "_mood".into(),
        name: " Mood ".into(),
        kind: AttrKind::Text,
        applies_to: vec![NodeKind::Comp],
        tag_kinds: None,
        single: false,
        searchable: true,
        display_format: Some("so {}".into()),
        url_format: None,
        list_format: None,
    };
    let made = attr::create(library, mood.clone(), &mut ctx).await.unwrap();
    assert_eq!((made.attr.name.as_str(), made.builtin), ("Mood", false));
    assert_eq!(slugs(&ctx).await.last().unwrap().0, "_mood");
    fails!(
        Error::AttrTaken,
        attr::create(library, mood.clone(), &mut ctx)
    );
    let with = |change: fn(&mut Attr)| {
        let mut attr = mood.clone();
        attr.slug = "_new".into();
        change(&mut attr);
        attr
    };
    for bad in [
        with(|a| a.slug = "new".into()),
        with(|a| a.slug = "_New".into()),
        with(|a| a.slug = "__new".into()),
        with(|a| a.slug = "_".into()),
        with(|a| a.name = " ".into()),
        with(|a| a.applies_to = vec![]),
        with(|a| a.tag_kinds = Some(vec!["person".into()])),
        with(|a| a.display_format = Some("so".into())),
        with(|a| a.url_format = Some("javascript:{}".into())),
        with(|a| a.kind = AttrKind::Tag),
        with(|a| {
            a.list_format = Some(ListFormat {
                format: String::new(),
                sort: 0,
            })
        }),
    ] {
        fails!(Error::Invalid(_), attr::create(library, bad, &mut ctx));
    }

    // Two moods, which a search finds as people see them
    let (txn, inner) = ctx.write_library(library).await.unwrap();
    for value in ["sad", "slow"] {
        let new = said(
            "cmp",
            5,
            Some("_mood"),
            None,
            Some(Value::Text(value.into())),
        );
        tagging::add(new, &txn, inner).await.unwrap();
    }
    txn.commit().await.unwrap();
    let find = CompFilter {
        q: "so sad".into(),
        ..Default::default()
    };
    let found = comp::search(library, find, first_page(), &ctx)
        .await
        .unwrap();
    assert_eq!(found.records.len(), 1);
    assert_eq!(attr::get(library, "_mood", &ctx).await.unwrap().uses, 2);

    // What's absent stays, and null doesn't
    let input: UpdateAttr =
        serde_json::from_str(r#"{"display_format": null, "applies_to": ["comp", "rec"]}"#).unwrap();
    let info = attr::update(library, "_mood", input, &mut ctx)
        .await
        .unwrap();
    assert_eq!(info.attr.display_format, None);
    assert_eq!(info.attr.name, "Mood");
    assert_eq!(info.attr.applies_to.len(), 2);
    // It still has to allow what's there
    let single = UpdateAttr {
        single: Some(true),
        ..Default::default()
    };
    let elsewhere = UpdateAttr {
        applies_to: Some(vec![NodeKind::Rec]),
        ..Default::default()
    };
    fails!(
        Error::Invalid(_),
        attr::update(library, "_mood", single, &mut ctx),
        attr::update(library, "_mood", elsewhere, &mut ctx),
        attr::update(library, "composer", UpdateAttr::default(), &mut ctx),
        attr::delete(library, "composer", &mut ctx),
    );

    attr::delete(library, "_mood", &mut ctx).await.unwrap();
    assert_eq!(slugs(&ctx).await, all);
    let comp = comp::get(library, nth("cmp", 5), &ctx).await.unwrap();
    assert!(comp.info.taggings.is_empty());

    let mut reader = Ctx::test_as(&app, Principal::User(UserId::new()), READ);
    assert_eq!(slugs(&reader).await, all);
    fails!(
        Error::Forbidden(Permission::Write),
        attr::create(library, mood, &mut reader),
        attr::update(library, "_born", UpdateAttr::default(), &mut reader),
        attr::delete(library, "_born", &mut reader),
    );
}

/// Two works by Dvořák, one with parts, one by nobody, and three recordings.
async fn with_music(ctx: &mut Ctx) -> LibraryId {
    let library = CreateLibrary {
        name: "Music".into(),
    };
    let id = library::create(library, ctx).await.unwrap().id;
    let (txn, _) = ctx.write_library(id).await.unwrap();
    // The ids are filled up with zeros below, as `nth` does
    let sql = "
        INSERT INTO comp VALUES ('cmp_1', NULL, NULL, 'Symphony No. 9', NULL),
          ('cmp_2', 'cmp_1', 1, 'Largo', NULL), ('cmp_3', 'cmp_1', 0, 'Adagio', NULL),
          ('cmp_4', NULL, NULL, 'Symphony No. 10', NULL), ('cmp_5', NULL, NULL, 'Largo', NULL);
        INSERT INTO tag VALUES ('tag_1', 'person', 'Antonín Dvořák', 'Dvořák, Antonín', NULL),
          ('tag_2', 'type', 'symphony', NULL, NULL), ('tag_3', 'genre', 'classical', NULL, NULL),
          ('tag_4', 'person', 'Bernard Zed', 'Zed, Bernard', NULL), ('tag_5', NULL, 'live', NULL, NULL);
        INSERT INTO tag_implies VALUES ('tag_2', 'tag_3');
        INSERT INTO tagging (node_id, attr, tag_id, value, note) VALUES ('cmp_1', 'composer', 'tag_1', NULL, NULL),
          ('cmp_4', 'composer', 'tag_1', NULL, NULL), ('cmp_1', NULL, 'tag_2', NULL, NULL),
          ('cmp_1', '_nickname', NULL, 'New World', NULL);
        INSERT INTO rec VALUES ('rec_1', 'Zed, 1990', NULL), ('rec_2', 'Zed, 1980', NULL),
          ('rec_3', 'Somebody', NULL);
        INSERT INTO tagging (node_id, attr, tag_id, value, note) VALUES ('rec_1', '_recorded', NULL, '1990', NULL),
          ('rec_2', '_recorded', NULL, '1980-05', NULL), ('rec_1', '_conductor', 'tag_4', NULL, NULL);
        INSERT INTO track (id, rec_id, position, path, mtime, title, duration_ms) VALUES
          ('trk_1', 'rec_1', 0, '1', 0, 'I', 1000), ('trk_2', 'rec_1', 1, '2', 0, 'II', 2000),
          ('trk_3', 'rec_2', 0, '3', 0, 'II', NULL), ('trk_4', 'rec_3', 0, '4', 0, 'Largo', 5);
        INSERT INTO track_comp VALUES ('trk_1', 0, 'cmp_3'), ('trk_2', 0, 'cmp_2'),
          ('trk_3', 0, 'cmp_2'), ('trk_4', 0, 'cmp_5');
        INSERT INTO release VALUES ('rel_1', 'Nine', NULL), ('rel_2', 'Élan', NULL),
          ('rel_3', 'Nine', NULL);
        INSERT INTO release_rec VALUES ('rel_1', 0, 'rec_3'), ('rel_1', 1, 'rec_1');
        INSERT INTO tagging (node_id, attr, tag_id, value, note) VALUES ('rel_1', '_artist', 'tag_4', NULL, NULL),
          ('rel_1', '_released', NULL, '1991', NULL), ('rel_3', '_released', NULL, '1985', NULL);";
    let mut whole = String::new();
    for (n, piece) in sql.split('_').enumerate() {
        whole += if n == 0 { "" } else { "_" };
        let digit = piece.starts_with(|c: char| c.is_ascii_digit()) && piece[1..].starts_with('\'');
        whole += if digit { ZEROS } else { "" };
        whole += piece;
    }
    txn.call(move |conn| conn.execute_batch(&whole))
        .await
        .unwrap();
    txn.commit().await.unwrap();
    id
}

fn value<'a>(taggings: &'a [Tagging], attr: &str) -> Option<&'a str> {
    let found = taggings.iter().find(|t| t.attr.as_deref() == Some(attr))?;
    found.value.as_deref()
}

const ZEROS: &str = "0000000000000000000000000";

fn nth<T: std::str::FromStr<Err: std::fmt::Debug>>(kind: &str, n: u8) -> T {
    format!("{kind}_{ZEROS}{n}").parse().unwrap()
}

#[tokio::test]
async fn comps_are_found_and_sorted() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let find = async |q: &str, tag_id: Option<u8>, attr: Option<&str>| {
        let filter = CompFilter {
            q: q.into(),
            tag_id: tag_id.map(|n| nth("tag", n)),
            attr: attr.map(String::from),
        };
        let found = comp::search(library, filter, first_page(), &ctx).await;
        let ids = found.unwrap().records.into_iter().map(|c| c.id.to_string());
        ids.map(|id| id[id.len() - 1..].parse().unwrap())
            .collect::<Vec<u8>>()
    };
    // Works, by composer and number, and last what has no composer
    assert_eq!(find("", None, None).await, [1, 4, 5]);
    // A part only if its own name matches
    assert_eq!(find("dvorak", None, None).await, [1, 4]);
    assert_eq!(find("dvorak largo", None, None).await, [2]);
    assert_eq!(find("largo", None, None).await, [2, 5]);
    assert_eq!(find("new world", None, None).await, [1]);
    // A symphony is classical
    assert_eq!(find("", Some(3), None).await, [1]);
    assert_eq!(find("", Some(1), Some("composer")).await, [1, 4]);
    assert_eq!(find("", Some(1), Some("")).await, [0u8; 0]);

    let mut page = first_page();
    page.limit = 2;
    page.cursor = Some("".into()); // Also the first page
    let first = comp::search(library, CompFilter::default(), page, &ctx)
        .await
        .unwrap();
    let page = PageRef {
        limit: 2,
        cursor: first.next_cursor,
    };
    let second = comp::search(library, CompFilter::default(), page, &ctx)
        .await
        .unwrap();
    assert_eq!(second.records.len(), 1);
    assert_eq!(second.records[0].id, nth("cmp", 5));
    assert_eq!(second.next_cursor, None);
}

#[tokio::test]
async fn a_part_says_what_it_is_part_of() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;

    let work = comp::get(library, nth("cmp", 1), &ctx).await.unwrap();
    assert!(work.info.path.is_empty());
    let parts: Vec<_> = work.parts.iter().map(|part| &part.name).collect();
    assert_eq!(parts, ["Adagio", "Largo"]);
    assert_eq!(work.info.taggings.len(), 3);

    let part = comp::get(library, nth("cmp", 2), &ctx).await.unwrap();
    assert_eq!(part.info.path[0].name, "Symphony No. 9");
    let composer = &part.info.inherited[0];
    assert_eq!(composer.attr.as_deref(), Some("composer"));
    assert_eq!(composer.tag.as_ref().unwrap().name, "Antonín Dvořák");
    assert_eq!(part.info.inherited.len(), 1);
    assert!(part.info.taggings.is_empty());

    fails!(
        Error::NotFound("composition"),
        comp::get(library, nth("cmp", 9), &ctx)
    );
}

#[tokio::test]
async fn a_work_has_all_its_parts_and_how_they_differ() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let (txn, _) = ctx.write_library(library).await.unwrap();
    // The Largo repeats the work's composer and type. Its first part has another composer, and the
    // part of that has the work's composer again.
    let sql = "
        INSERT INTO comp VALUES ('cmp_#6', 'cmp_#2', 1, 'b', NULL), ('cmp_#7', 'cmp_#2', 0, 'a', NULL),
          ('cmp_#8', 'cmp_#7', 0, 'aa', NULL);
        INSERT INTO tagging (node_id, attr, tag_id, value, note) VALUES ('cmp_#2', 'composer', 'tag_#1', NULL, NULL),
          ('cmp_#2', NULL, 'tag_#2', NULL, NULL), ('cmp_#2', '_nickname', NULL, 'Going Home', NULL),
          ('cmp_#7', 'composer', 'tag_#4', NULL, NULL), ('cmp_#7', NULL, 'tag_#5', NULL, NULL),
          ('cmp_#8', 'composer', 'tag_#1', NULL, NULL), ('cmp_#8', NULL, 'tag_#5', NULL, NULL),
          ('cmp_#6', 'composer', 'tag_#1', NULL, NULL), ('cmp_#6', 'composer', 'tag_#4', NULL, NULL);";
    let sql = sql.replace('#', ZEROS);
    txn.call(move |conn| conn.execute_batch(&sql))
        .await
        .unwrap();
    txn.commit().await.unwrap();

    fn show(parts: &[comp::Part]) -> String {
        let parts = parts.iter().map(|part| {
            let said = part.taggings.iter().map(|t| match (&t.tag, &t.value) {
                (Some(tag), _) => tag.name.clone(),
                (_, value) => value.clone().unwrap(),
            });
            let mut said: Vec<_> = said.collect();
            said.sort();
            format!("{}[{}]({})", part.name, said.join(", "), show(&part.parts))
        });
        parts.collect::<Vec<_>>().join(" ")
    }
    let work = comp::get(library, nth("cmp", 1), &ctx).await.unwrap();
    assert_eq!(
        show(&work.parts),
        "Adagio[]() Largo[Going Home](a[Bernard Zed, live](aa[Antonín Dvořák]()) \
         b[Antonín Dvořák, Bernard Zed]())"
    );
    // It's the same from further down
    let part = comp::get(library, nth("cmp", 7), &ctx).await.unwrap();
    assert_eq!(show(&part.parts), "aa[Antonín Dvořák]()");
    let last = comp::get(library, nth("cmp", 8), &ctx).await.unwrap();
    assert!(last.parts.is_empty());
}

#[tokio::test]
async fn a_comp_has_its_recs_and_which_track_plays_what() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let (txn, _) = ctx.write_library(library).await.unwrap();
    // One track of the whole symphony, one that runs through both movements, and one that also has
    // another work
    let sql = "
        INSERT INTO rec VALUES ('rec_#4', 'Whole', NULL), ('rec_#5', 'Both', NULL);
        INSERT INTO track (id, rec_id, position, path, mtime, title, duration_ms) VALUES
          ('trk_#5', 'rec_#4', 0, '5', 0, 'All', 50), ('trk_#6', 'rec_#5', 0, '6', 0, 'I-II', 60),
          ('trk_#7', 'rec_#5', 1, '7', 0, 'Else', 7);
        INSERT INTO track_comp VALUES ('trk_#5', 0, 'cmp_#1'), ('trk_#6', 0, 'cmp_#3'),
          ('trk_#6', 1, 'cmp_#2'), ('trk_#6', 2, 'cmp_#5'), ('trk_#7', 0, 'cmp_#5');";
    let sql = sql.replace('#', ZEROS);
    txn.call(move |conn| conn.execute_batch(&sql))
        .await
        .unwrap();
    txn.commit().await.unwrap();

    let show = async |n| {
        let comp = comp::get(library, nth("cmp", n), &ctx).await.unwrap();
        let recs = comp.recs.iter().map(|rec| {
            let tracks = rec.tracks.iter().map(|track| {
                let comps = track.comp_ids.iter().map(|id| id.to_string());
                let comps: Vec<_> = comps.map(|id| id[id.len() - 1..].to_owned()).collect();
                format!("{}={}", track.title, comps.join("+"))
            });
            let tracks = tracks.collect::<Vec<_>>().join(", ");
            format!("{} {:?} [{tracks}]", rec.name, rec.duration_ms)
        });
        recs.collect::<Vec<_>>()
    };
    assert_eq!(
        show(1).await,
        [
            "Zed, 1990 Some(3000) [I=3, II=2]",
            "Both Some(60) [I-II=3+2]",
            "Whole Some(50) [All=1]",
            "Zed, 1980 None [II=2]",
        ]
    );
    // For a movement, a track of the whole symphony counts as one of the whole movement
    assert_eq!(
        show(3).await,
        [
            "Zed, 1990 Some(1000) [I=3]",
            "Both Some(60) [I-II=3]",
            "Whole Some(50) [All=3]",
        ]
    );
    assert!(show(4).await.is_empty());
}

#[tokio::test]
async fn recs_say_what_they_play() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let find = async |filter: RecFilter| {
        let found = rec::search(library, filter, first_page(), &ctx).await;
        found.unwrap().records
    };
    let names = |recs: &[rec::RecInfo]| recs.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
    let playing = |n| RecFilter {
        comp_id: Some(nth("cmp", n)),
        ..Default::default()
    };

    let all = find(RecFilter::default()).await;
    assert_eq!(names(&all), ["Zed, 1980", "Zed, 1990", "Somebody"]);
    // One movement, and all of them
    assert_eq!(all[0].comps[0].name, "Largo");
    assert_eq!(all[1].comps[0].name, "Symphony No. 9");
    assert_eq!(all[1].duration_ms, Some(3000));

    assert_eq!(names(&find(playing(1)).await), ["Zed, 1980", "Zed, 1990"]);
    assert_eq!(names(&find(playing(3)).await), ["Zed, 1990"]);
    let conducted = RecFilter {
        tag_id: Some(nth("tag", 4)),
        attr: Some("_conductor".into()),
        ..playing(1)
    };
    assert_eq!(names(&find(conducted).await), ["Zed, 1990"]);
    let q = RecFilter {
        q: "bernard symphony".into(),
        ..Default::default()
    };
    assert_eq!(names(&find(q).await), ["Zed, 1990"]);

    let rec = rec::get(library, nth("rec", 1), &ctx).await.unwrap();
    assert_eq!(value(&rec.info.taggings, "_recorded"), Some("1990"));
    assert_eq!(rec.releases[0].name, "Nine");
    let tracks: Vec<_> = rec.tracks.iter().map(|t| &t.comps[0].name).collect();
    assert_eq!(tracks, ["Adagio", "Largo"]);
    fails!(
        Error::NotFound("recording"),
        rec::get(library, nth("rec", 9), &ctx)
    );
}

#[tokio::test]
async fn releases_say_what_is_on_them() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let find = async |q: &str, tag_id: Option<u8>| {
        let filter = ReleaseFilter {
            q: q.into(),
            tag_id: tag_id.map(|n| nth("tag", n)),
            attr: tag_id.map(|_| "_artist".into()),
        };
        let found = release::search(library, filter, first_page(), &ctx).await;
        let found = found.unwrap().records.into_iter();
        found
            .map(|r| {
                let released = value(&r.taggings, "_released").map(String::from);
                (r.name, released)
            })
            .collect::<Vec<_>>()
    };
    let elan = ("Élan".to_string(), None);
    let nine = |year: &str| ("Nine".to_string(), Some(year.to_string()));
    assert_eq!(
        find("", None).await,
        [elan.clone(), nine("1991"), nine("1985")] // One has an artist
    );
    assert_eq!(find("elan", None).await, [elan]);
    assert_eq!(find("nine zed", None).await, [nine("1991")]);
    assert_eq!(find("", Some(4)).await, [nine("1991")]);

    let nine = release::get(library, nth("rel", 1), &ctx).await.unwrap();
    assert_eq!(
        nine.info.taggings[0].tag.as_ref().unwrap().name,
        "Bernard Zed"
    );
    let recs: Vec<_> = nine.recs.iter().map(|rec| &rec.name).collect();
    assert_eq!(recs, ["Somebody", "Zed, 1990"]);
    assert_eq!(nine.recs[1].comps[0].name, "Symphony No. 9");
    assert_eq!(value(&nine.recs[1].taggings, "_recorded"), Some("1990"));
    fails!(
        Error::NotFound("release"),
        release::get(library, nth("rel", 9), &ctx)
    );
}

#[tokio::test]
async fn tags_say_where_they_are_used() {
    let (app, _dir) = App::test().await;
    let mut ctx = Ctx::test(&app);
    let library = with_music(&mut ctx).await;
    let find = async |q: &str, kind: Option<&str>, attr: Option<&str>| {
        let filter = TagFilter {
            q: q.into(),
            kind: kind.map(String::from),
            attr: attr.map(String::from),
        };
        let found = tag::search(library, filter, first_page(), &ctx).await;
        let found = found.unwrap().records.into_iter();
        found
            .map(|info| (info.tag.name, info.uses))
            .collect::<Vec<_>>()
    };
    let dvorak = ("Antonín Dvořák".to_string(), 2);
    let zed = ("Bernard Zed".to_string(), 2); // He conducts, and has a release
    assert_eq!(find("", Some("person"), None).await, [dvorak.clone(), zed]);
    assert_eq!(find("dvor", None, Some("composer")).await, [dvorak]);
    assert_eq!(find("", Some(""), None).await, [("live".to_string(), 0)]);
    // There's a symphony, which is classical
    let classical = ("classical".to_string(), 1);
    assert_eq!(find("", Some("genre"), None).await, [classical]);

    let zed = tag::get(library, nth("tag", 4), &ctx).await.unwrap();
    let uses: Vec<_> = zed.uses.iter().map(|u| (u.on, u.count)).collect();
    assert_eq!(uses, [(TagUseOn::Rec, 1), (TagUseOn::Release, 1)]);

    let classical = tag::get(library, nth("tag", 3), &ctx).await.unwrap();
    assert_eq!(classical.implied_by[0].name, "symphony");
    assert_eq!(classical.uses.len(), 1);
    assert_eq!(classical.uses[0].on, TagUseOn::Comp);
    assert_eq!(
        (&classical.uses[0].attr, classical.uses[0].count),
        (&None, 1)
    );
    fails!(
        Error::NotFound("tag"),
        tag::get(library, nth("tag", 9), &ctx)
    );
}

#[tokio::test]
async fn music_needs_permission_to_read() {
    let (app, _dir) = App::test().await;
    let library = with_music(&mut Ctx::test(&app)).await;
    let ctx = Ctx::test_as(&app, Principal::User(UserId::new()), NONE);
    fails!(
        Error::Forbidden(Permission::Read),
        comp::search(library, CompFilter::default(), first_page(), &ctx),
        comp::get(library, nth("cmp", 1), &ctx),
        rec::search(library, RecFilter::default(), first_page(), &ctx),
        rec::get(library, nth("rec", 1), &ctx),
        release::search(library, ReleaseFilter::default(), first_page(), &ctx),
        release::get(library, nth("rel", 1), &ctx),
        tag::search(library, TagFilter::default(), first_page(), &ctx),
        tag::get(library, nth("tag", 1), &ctx),
    );
}

#[tokio::test]
async fn a_new_library_looks_for_its_music() {
    let (app, dir) = App::test().await;
    let media = dir.path().join("media");
    let mut ctx = Ctx::test(&app);
    let library = new_library("L", &mut ctx).await;
    let folder = async |ctx: &Ctx| library::get(library, ctx).await.unwrap().media_root_subpath;
    let (txn, _) = ctx.write_library(library).await.unwrap();
    let sql = "INSERT INTO rec (id, name) VALUES ('rec_x', 'R');
        WITH RECURSIVE n(n) AS (SELECT 100 UNION ALL SELECT n + 1 FROM n WHERE n < 209)
        INSERT INTO track (id, rec_id, position, path, mtime, title)
        SELECT 'trk_00000000000000000000000' || n, 'rec_x', n, n || '.m4a', 0, 'T' FROM n";
    txn.call(move |conn| conn.execute_batch(sql)).await.unwrap();
    txn.commit().await.unwrap();
    let add = |n: u8| std::fs::write(media.join(format!("{n}.m4a")), "").unwrap();

    // Half of the first 100 isn't enough, and the others don't count
    (100..150).chain(200..210).for_each(add);
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(folder(&ctx).await, None);
    add(150);
    library::refresh(&mut ctx).await.unwrap();
    let found = Some(String::new());
    assert_eq!(folder(&ctx).await, found);

    // It has one now, so it stays, whatever happens to the music
    (100..151).for_each(|n| std::fs::remove_file(media.join(format!("{n}.m4a"))).unwrap());
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(folder(&ctx).await, found);

    // It can also be in a folder of the media root, but only in one
    let forget = async |ctx: &mut Ctx| {
        let none = UpdateLibrary {
            media_root_subpath: Some(None),
            ..UpdateLibrary::default()
        };
        library::update(library, none, ctx).await.unwrap();
    };
    let fill = |name: &str| {
        let folder = media.join(name);
        std::fs::create_dir(&folder).unwrap();
        (100..151).for_each(|n| std::fs::write(folder.join(format!("{n}.m4a")), "").unwrap());
    };
    forget(&mut ctx).await;
    fill("#recycle");
    std::fs::create_dir(media.join("Other")).unwrap();
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(folder(&ctx).await, None);
    fill("Opera");
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(folder(&ctx).await.as_deref(), Some("Opera"));
    forget(&mut ctx).await;
    fill("Opera 2");
    library::refresh(&mut ctx).await.unwrap();
    assert_eq!(folder(&ctx).await, None);

    // What we knew goes with it
    library::delete(library, &mut ctx).await.unwrap();
    let txn = ctx.read_app().await.unwrap();
    let known = repo::server_library::get(library, &txn).await.unwrap();
    assert!(known.is_none());
}

#[tokio::test]
async fn players_play_what_you_choose() {
    let house = House::new(&["Den", "Porch"]).await;
    let (app, _dir) = App::test_with(&house).await;
    let mut ctx = Ctx::test(&app);
    let players = player::list(&ctx).await.unwrap();
    let names: Vec<_> = players.iter().map(|player| player.name.as_str()).collect();
    assert_eq!(names, ["Den", "Porch"]);
    let den = players[0].id.clone();

    let library = with_music(&mut ctx).await;
    let (txn, _) = ctx.write_library(library).await.unwrap();
    let sql = "UPDATE track SET path = path || '.m4a'";
    txn.call(move |conn| conn.execute_batch(sql)).await.unwrap();
    txn.commit().await.unwrap();
    let play = async |what: serde_json::Value, ctx: &Ctx| {
        let mut body = json!({"library_id": library});
        let all = body.as_object_mut().unwrap();
        all.extend(what.as_object().unwrap().clone());
        player::play(&den, serde_json::from_value(body).unwrap(), ctx).await
    };
    let id = |kind: &str, n: u8| format!("{kind}_{ZEROS}{n}");
    let rec = |n| json!({"kind": "rec", "rec_id": id("rec", n)});
    let refused = play(json!({"what": rec(1)}), &ctx).await;
    assert!(matches!(refused, Err(Error::NoMusicFolder)));
    let folder = UpdateLibrary {
        media_root_subpath: Some(Some(String::new())),
        ..UpdateLibrary::default()
    };
    library::update(library, folder, &mut ctx).await.unwrap();

    // The titles in the queue, with what's playing in brackets
    let shows = async |ctx: &Ctx| {
        let status = player::list(ctx).await.unwrap().remove(0).status;
        let index = status.and_then(|status| status.index);
        let queue = player::queue(&den, ctx).await.unwrap();
        let show = |(n, entry): (usize, &player::PlayerEntry)| {
            let track = entry.track.as_ref().unwrap();
            let title = format!("{} {}", track.rec_name, entry.title.as_ref().unwrap());
            if index == Some(n) {
                format!("[{title}]")
            } else {
                title
            }
        };
        Vec::from_iter(queue.iter().enumerate().map(show)).join(", ")
    };
    let comp = |n| json!({"kind": "comp", "comp_id": id("cmp", n)});
    let cases = [
        (json!({"what": rec(1)}), "[Zed, 1990 I], Zed, 1990 II"),
        (
            json!({"what": rec(1), "start_at": id("trk", 2)}),
            "Zed, 1990 I, [Zed, 1990 II]",
        ),
        // The longest recording, from one part
        (
            json!({"what": comp(1), "start_at": id("cmp", 2)}),
            "Zed, 1990 I, [Zed, 1990 II]",
        ),
        (
            json!({"what": {"kind": "comp", "comp_id": id("cmp", 1), "rec_id": id("rec", 2)}}),
            "[Zed, 1980 II]",
        ),
        // Only one part
        (json!({"what": comp(2)}), "[Zed, 1990 II]"),
        (
            json!({"what": {"kind": "release", "release_id": id("rel", 1)}, "start_at": id("rec", 1)}),
            "Somebody Largo, [Zed, 1990 I], Zed, 1990 II",
        ),
        // One of the two works has no recording
        (
            json!({"what": {"kind": "composer", "tag_id": id("tag", 1)}, "start_at": id("cmp", 1)}),
            "[Zed, 1990 I], Zed, 1990 II",
        ),
        (
            json!({"what": {"kind": "track", "track_id": id("trk", 4)}, "when": "next"}),
            "[Zed, 1990 I], Somebody Largo, Zed, 1990 II",
        ),
        (
            json!({"what": rec(2), "when": "last"}),
            "[Zed, 1990 I], Somebody Largo, Zed, 1990 II, Zed, 1980 II",
        ),
    ];
    for (what, expected) in cases {
        play(what.clone(), &ctx).await.unwrap();
        let mut seen = Seen::default();
        let shown = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while shows(&ctx).await != expected {
                player::changes(&mut seen, &ctx).await.unwrap();
            }
        });
        assert!(shown.await.is_ok(), "{what}: {}", shows(&ctx).await);
    }

    // A device that plays by itself gets the same tracks
    let body = json!({"library_id": library, "what": rec(1), "start_at": id("trk", 2)});
    let alone = player::tracks_to_play(serde_json::from_value(body).unwrap(), &ctx).await;
    let alone = alone.unwrap();
    let ids: Vec<_> = alone
        .entries
        .iter()
        .map(|entry| entry.track.as_ref().unwrap().id.to_string())
        .collect();
    assert_eq!((ids, alone.start_at), (vec![id("trk", 1), id("trk", 2)], 1));

    // Shuffled, a recording stays whole if there are others. Otherwise its tracks are mixed
    let release = json!({"kind": "release", "release_id": id("rel", 1)});
    let queued = || {
        let queue = house.inside().speakers[0].queue.clone();
        let track = |(url, _): &(String, String)| url.split('/').rev().nth(1)?.chars().last();
        queue.iter().filter_map(track).collect::<String>()
    };
    for (what, orders) in [(release, ["412", "124"]), (rec(1), ["12", "21"])] {
        let mut seen = std::collections::HashSet::new();
        // Ending without both is as likely as 50 heads in a row
        for _ in 0..50 {
            let shuffle = json!({"what": what, "shuffle": true});
            play(shuffle, &ctx).await.unwrap();
            assert!(orders.contains(&queued().as_str()), "{}", queued());
            seen.insert(queued());
            if seen.len() == 2 {
                break;
            }
        }
        assert_eq!(seen.len(), 2, "{what}: only {seen:?}");
    }
    play(json!({"what": rec(1)}), &ctx).await.unwrap();
    let mut seen = Seen::default();
    while shows(&ctx).await != "[Zed, 1990 I], Zed, 1990 II" {
        player::changes(&mut seen, &ctx).await.unwrap();
    }

    // The speaker is told what people want to read
    let queue = player::queue(&den, &ctx).await.unwrap();
    assert_eq!(queue[0].artist.as_deref(), Some("Zed, 1990"));
    assert_eq!(queue[0].album.as_deref(), Some("Symphony No. 9"));
    let comps = &queue[0].track.as_ref().unwrap().comps;
    assert_eq!(
        (&*comps[0].name, &*comps[0].path[0].name),
        ("Adagio", "Symphony No. 9")
    );

    // What can't be played changes nothing
    house.log();
    let nothing = [
        json!({"what": comp(4)}),
        json!({"what": rec(9)}),
        json!({"what": rec(1), "start_at": id("trk", 4)}),
    ];
    for what in nothing {
        let refused = play(what.clone(), &ctx).await;
        assert!(matches!(refused, Err(Error::Invalid(_))), "{what}");
    }
    let loud = UpdatePlayer {
        volume: Some(101),
        ..UpdatePlayer::default()
    };
    assert!(player::update(&den, loud, &ctx).await.is_err());
    assert_eq!(house.log(), [""; 0]);

    // Somebody who may only play controls it, but doesn't see what's in the library
    let only = |play, read| {
        let permission = PermissionSet {
            admin: false,
            read,
            write: false,
            play,
        };
        Ctx::test_as(&app, Principal::User(UserId::new()), permission)
    };
    let can_play = only(true, false);
    player::control(&den, Action::Pause, &can_play)
        .await
        .unwrap();
    let queue = player::queue(&den, &can_play).await.unwrap();
    assert!(queue[0].title.is_some() && queue[0].track.is_none());
    let refused = play(json!({"what": rec(1)}), &can_play).await;
    assert!(matches!(refused, Err(Error::Forbidden(Permission::Read))));
    let refused = player::list(&only(false, true)).await;
    assert!(matches!(refused, Err(Error::Forbidden(Permission::Play))));
}
