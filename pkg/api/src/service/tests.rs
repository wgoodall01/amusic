use super::api_key::{self, CreateApiKey};
use super::user::{self, CreateUser, FirstTimeSetup, UpdateUser};
use crate::app::App;
use crate::context::{Ctx, Permission, Principal};
use crate::db::AppReadTxn;
use crate::error::Error;
use crate::model::{ApiKeyId, PermissionSet, UserId};
use crate::page::PageRef;
use crate::repo;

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
        password: "correct horse".into(),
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
async fn an_api_key_cant_make_another() {
    let (app, _dir) = App::test().await;
    let key = || CreateApiKey {
        name: "key".into(),
        owner: None,
        permission: READ,
    };
    let principal = Principal::ApiKey(ApiKeyId::new());
    fails!(
        Error::NotForApiKeys,
        api_key::create(key(), &mut Ctx::test_as(&app, principal, READ))
    );
    // Unless it's an admin's
    let mut admin = Ctx::test_as(&app, principal, PermissionSet::ADMIN);
    assert!(api_key::create(key(), &mut admin).await.is_ok());

    let user = Principal::User(UserId::new());
    fails!(
        Error::NotYourApiKey,
        api_key::create(key(), &mut Ctx::test_as(&app, user, READ))
    );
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
    fails!(Error::AlreadySetUp, user::first_time_setup(ada(), &app));
}
