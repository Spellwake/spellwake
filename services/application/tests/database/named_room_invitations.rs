//! Named invitations at the SQL boundary: who a by-name invitation admits, and how it is released.
use super::{TestResult, account, connection, lobbies, set_auth_claims};
use serde_json::Value;
use tokio_postgres::Client;
use uuid::Uuid;

struct Player {
    account: Uuid,
    subject: Uuid,
    session: Uuid,
    username: String,
}

async fn player(c: &Client, account: Uuid) -> Result<Player, tokio_postgres::Error> {
    let r = c
        .query_one(
            "SELECT auth_subject,(test_fixture.claims_for_subject(auth_subject)->>'session_id')::uuid,username FROM app.account WHERE id=$1",
            &[&account],
        )
        .await?;
    Ok(Player {
        account,
        subject: r.get(0),
        session: r.get(1),
        username: r.get(2),
    })
}

/// The host's own verified request, the way the API relays it.
async fn invite(
    c: &Client,
    host: &Player,
    room: Uuid,
    username: &str,
) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    set_auth_claims(c, host.subject).await?;
    let invited: Value = c
        .query_one(
            "SELECT app.invite_room_player_by_username($1,$2,$3)",
            &[&room, &username, &Uuid::new_v4()],
        )
        .await?
        .get(0);
    c.batch_execute("RESET ROLE").await?;
    Ok(invited)
}

/// A join with no link, which is what an invited player's client sends.
async fn join(
    c: &Client,
    who: &Player,
    room: Uuid,
    hash: Option<&str>,
) -> Result<Value, tokio_postgres::Error> {
    c.batch_execute("SET ROLE service_role").await?;
    let joined: Value = c
        .query_one(
            "SELECT app.join_room_command($1,$2,$3,$4,$5)",
            &[&who.subject, &who.session, &Uuid::new_v4(), &room, &hash],
        )
        .await?
        .get(0);
    c.batch_execute("RESET ROLE").await?;
    Ok(joined)
}

async fn private_lobby(
    c: &Client,
) -> Result<(lobbies::Lobby, Player), Box<dyn std::error::Error + Send + Sync>> {
    let f = lobbies::lobby(c).await?;
    let profile: Uuid = c
        .query_one(
            "INSERT INTO app.table_profile_revision(key,revision_ref,rules_ref,minimum_seats,seat_capacity,admission_qualification_ref) VALUES($1,'fixture','fixture',2,4,'fixture:sql-only') RETURNING id",
            &[&Uuid::new_v4().to_string()],
        )
        .await?
        .get(0);
    c.execute(
        "UPDATE app.room SET profile_id=$1 WHERE id=$2",
        &[&profile, &f.room],
    )
    .await?;
    let host = player(c, f.host).await?;
    Ok((f, host))
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn a_named_invitation_admits_only_the_invited_account_and_only_while_active() -> TestResult {
    let c = connection().await?;
    let (f, host) = private_lobby(&c).await?;
    let guest = player(&c, account(&c).await?.0).await?;
    let stranger = player(&c, account(&c).await?.0).await?;

    assert_eq!(
        join(&c, &guest, f.room, None).await?["data"]["invitation"],
        "unavailable",
        "a private room refuses a player nobody invited"
    );

    let invited = invite(&c, &host, f.room, &guest.username.to_uppercase()).await?;
    assert_eq!(invited["status"], "success");
    assert_eq!(
        invited["data"]["invitedAccountId"],
        guest.account.to_string()
    );
    let named: String = c
        .query_one(
            "SELECT app.named_room_invitation_hash($1,$2)",
            &[&f.room, &guest.account],
        )
        .await?
        .get(0);
    let row = c
        .query_one(
            "SELECT issuer_id,state FROM app.invitation WHERE room_id=$1 AND token_hash=$2",
            &[&f.room, &named],
        )
        .await?;
    assert_eq!(row.get::<_, Uuid>(0), host.account);
    assert_eq!(row.get::<_, String>(1), "active");
    let notice = c
        .query_one(
            "SELECT source_ref,body::jsonb,read_at IS NULL FROM app.notification WHERE recipient_id=$1 AND source_kind='room_invite'",
            &[&guest.account],
        )
        .await?;
    assert_eq!(notice.get::<_, String>(0), f.room.to_string());
    assert_eq!(
        notice.get::<_, Value>(1)["invitedBy"],
        host.account.to_string()
    );
    assert!(notice.get::<_, bool>(2));

    assert_eq!(
        join(&c, &stranger, f.room, None).await?["data"]["invitation"],
        "unavailable",
        "an invitation by name admits nobody else"
    );
    let joined = join(&c, &guest, f.room, None).await?;
    assert_eq!(joined["status"], "success");
    assert_eq!(joined["data"]["resourceId"], f.room.to_string());
    assert!(joined["data"]["slotId"].is_string());

    assert_eq!(
        invite(&c, &host, f.room, &guest.username).await?["data"]["player"],
        "present",
        "a seated player is not invited again"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn inviting_again_keeps_one_invitation_and_a_revoked_one_stays_released() -> TestResult {
    let c = connection().await?;
    let (f, host) = private_lobby(&c).await?;
    let guest = player(&c, account(&c).await?.0).await?;

    assert_eq!(
        invite(&c, &host, f.room, &guest.username).await?["status"],
        "success"
    );
    c.execute(
        "UPDATE app.notification SET read_at=clock_timestamp() WHERE recipient_id=$1 AND source_kind='room_invite'",
        &[&guest.account],
    )
    .await?;
    assert_eq!(
        invite(&c, &host, f.room, &guest.username).await?["status"],
        "success"
    );
    let counts = c
        .query_one(
            "SELECT (SELECT count(*) FROM app.invitation WHERE room_id=$1),(SELECT count(*) FROM app.notification WHERE recipient_id=$2 AND source_kind='room_invite' AND read_at IS NULL)",
            &[&f.room, &guest.account],
        )
        .await?;
    assert_eq!(
        counts.get::<_, i64>(0),
        1,
        "one invitation for the room and player"
    );
    assert_eq!(
        counts.get::<_, i64>(1),
        1,
        "inviting again brings the update back as new"
    );

    let invitation: Uuid = c
        .query_one("SELECT id FROM app.invitation WHERE room_id=$1", &[&f.room])
        .await?
        .get(0);
    c.batch_execute("SET ROLE service_role").await?;
    let revoked: Value = c
        .query_one(
            "SELECT app.revoke_room_invitation_command($1,$2,$3,$4)",
            &[&host.subject, &host.session, &Uuid::new_v4(), &invitation],
        )
        .await?
        .get(0);
    c.batch_execute("RESET ROLE").await?;
    assert_eq!(revoked["status"], "success");
    assert_eq!(
        join(&c, &guest, f.room, None).await?["data"]["invitation"],
        "unavailable"
    );
    assert_eq!(
        invite(&c, &host, f.room, &guest.username).await?["data"]["invitation"],
        "revoked"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires isolated migrated Postgres"]
async fn only_the_host_invites_and_never_across_a_block() -> TestResult {
    let c = connection().await?;
    let (f, host) = private_lobby(&c).await?;
    let guest = player(&c, account(&c).await?.0).await?;
    let blocked = player(&c, account(&c).await?.0).await?;

    assert_eq!(
        invite(&c, &guest, f.room, &blocked.username).await?["data"]["room"],
        "unavailable",
        "a player who is not the host invites nobody"
    );
    assert_eq!(
        invite(&c, &host, f.room, &host.username).await?["data"]["player"],
        "unavailable",
        "the host is not their own guest"
    );
    assert_eq!(
        invite(&c, &host, f.room, "nobody_by_this_name").await?["data"]["player"],
        "unavailable"
    );
    c.execute(
        "INSERT INTO app.block(blocker_id,blocked_id,created_at) VALUES($1,$2,clock_timestamp())",
        &[&blocked.account, &host.account],
    )
    .await?;
    assert_eq!(
        invite(&c, &host, f.room, &blocked.username).await?["data"]["player"],
        "unavailable",
        "a block reads the same as a player who does not exist"
    );
    let left = c
        .query_one(
            "SELECT (SELECT count(*) FROM app.invitation WHERE room_id=$1),(SELECT count(*) FROM app.notification WHERE source_kind='room_invite' AND recipient_id IN ($2,$3))",
            &[&f.room, &blocked.account, &host.account],
        )
        .await?;
    assert_eq!(left.get::<_, i64>(0), 0);
    assert_eq!(left.get::<_, i64>(1), 0);
    Ok(())
}
