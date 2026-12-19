use rv_teams::{service::to_html, translate::*};
use serde_json::json;

#[test]
fn adjacent_text_stays_outside_the_mention() {
    let raw = json!({"properties":{"mentions":[{"itemid":0,"mri":"8:orgid:abc"}]}});
    let result = convert(
        r#"<span itemtype="http://schema.skype.com/Mention" itemid="0">Ada Lovelace</span>désolé"#,
        &mentions_of(&raw),
    );
    assert_eq!(result.text, "@abc désolé");
}

#[test]
fn mail_addresses_keep_underscores() {
    for s in [
        "fusion_2026_clients@example.org",
        "fusion_2026_clients_@example.org",
        "_fusion_2026_clients_@example.org",
        "fusion__2026__clients@example.org",
    ] {
        assert_eq!(to_html(s), format!("<p>{s}</p>"));
    }
}

#[test]
fn long_replies_keep_the_end_of_the_quote() {
    let text = "é".repeat(300);
    let quote = reply_quote(&json!({"id":"123", "content":text}), &Directory::default()).unwrap();
    assert!(quote.contains(&text));
}

#[test]
fn meetings_can_be_listed_before_anyone_speaks() {
    let entry = listed_chat(&json!({"id":"19:meeting_abc@thread.v2","threadProperties":{"topic":"Weekly"}})).unwrap();
    assert_eq!(entry["chatType"], "meeting");
    assert_eq!(entry["title"], "Weekly");
    assert!(entry.get("lastMessage").is_none());
    assert!(listed_chat(&json!({"id":"19:empty@thread.v2"})).is_none());
}

#[test]
fn incomplete_presence_updates_do_not_sign_people_out() {
    let rows = rv_teams::service::presence_rows(
        &json!({"presence":[{"mri":"8:orgid:me","presence":{"activity":"AvailableIdle"}},{"mri":"8:orgid:peer","presence":{"availability":"PresenceUnknown"}}]}),
    );
    assert_eq!(rows.len(), 0);
}

#[test]
fn a_reused_stream_follows_its_new_presenter() {
    use rv_teams::{
        datachannel::{Routing, Source},
        sdp::{Label, VideoSlot},
    };
    let mut routes = Routing::default();
    let slots = [VideoSlot { stream_id: 1, stream: "screen".into(), label: Label::Screen, mid: "1".into() }];
    for user in ["one", "two"] {
        routes.plan(&slots, &[(user.to_owned(), vec![Source { id: 1, screen: true, live: true }])].into());
        assert_eq!(routes.shown(&slots)[0].1, user);
    }
}

#[test]
fn invitations_include_the_context_needed_before_the_first_join() {
    let thread = "19:meeting_NmE=@thread.v2";
    let tenant = "aaaa1111-2222-3333-4444-555555555555";
    let organizer = "bbbb1111-2222-3333-4444-555555555555";
    let link = meetup_link(thread, "0", tenant, organizer);
    let join = rv_teams::calling::invitation(&link).unwrap();
    assert_eq!(join.thread, thread);
    assert_eq!(join.organizer, organizer);
    assert_eq!(join.tenant, tenant);
    assert_eq!(join.message, "0");
    assert!(meeting_thread(&link.replace("teams.microsoft.com", "teams.microsoft.com.example.org")).is_none());
    assert!(meeting_thread(&link.replace("NmE", "%2f")).is_none());
    assert!(rv_teams::calling::invitation(&link.replace(organizer, "not-a-guid")).is_none());
}

#[test]
fn quotes_only_jump_inside_their_conversation() {
    let rid = "19:chat@thread.v2";
    let link = permalink(rid, "123");
    assert_eq!(quoted_message_id(rid, &link), Some(message_id(rid, "123")));
    assert_eq!(quoted_message_id("19:another@thread.v2", &link), None);
    assert_eq!(quoted_message_id(rid, "https://other.example/123"), None);
}

#[test]
fn pasted_images_have_distinct_inline_sources_without_a_file_link() {
    let files = ["pasted-image-a.png", "image-collee-b.png"].map(
        |title| json!({"title":title,"fileInfo":{"fileUrl":format!("https://contoso.sharepoint.com/sites/x/{title}")}}),
    );
    let encoded = file_attachments(&json!({"properties":{"files":files}})).unwrap();
    let images: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    for (i, file) in files.iter().enumerate() {
        assert_eq!(images[i], json!({"image_url":file["fileInfo"]["fileUrl"]}));
    }
}

#[test]
fn plain_urls_are_anchors_outside_code_and_existing_links() {
    let url = "https://example.org/jira/browse/IN-5765";
    assert_eq!(to_html(url), format!(r#"<p><a href="{url}">{url}</a></p>"#));
    let input =
        "Voir (https://example.org/a_(b)?x=1&y=_ok_). http://x.org! `https://code.org` [docs](https://site.org)";
    let escaped = "https://example.org/a_(b)?x=1&amp;y=_ok_";
    assert_eq!(
        to_html(input),
        format!(
            r#"<p>Voir (<a href="{escaped}">{escaped}</a>). <a href="http://x.org">http://x.org</a>! <code>https://code.org</code> <a href="https://site.org">docs</a></p>"#
        )
    );
}

#[test]
fn group_creation_prefers_the_body_and_only_accepts_group_locations() {
    let location = Some("/v1/threads/19:second@thread.v2/");
    for body in [
        json!({"threadResource":{"id":"19:first@thread.v2"}}),
        json!({"id":"19:first@thread.v2"}),
        json!({"id":"request-id", "threadId":"19:first@thread.v2"}),
    ] {
        assert_eq!(created_group_id(&body, location).as_deref(), Some("19:first@thread.v2"));
    }
    assert_eq!(created_group_id(&json!(null), location).as_deref(), Some("19:second@thread.v2"));
    for bad in [
        "",
        "/v1/threads/19:x@thread.v2/messages",
        "/v1/threads/19:x%2Fy@thread.v2",
        "/v1/threads/19:meeting_x@thread.v2",
        "/v1/threads/19:x@thread.tacv2",
    ] {
        assert_eq!(created_group_id(&json!({}), Some(bad)), None);
    }
}

#[test]
fn the_new_chat_picker_only_matches_complete_unnamed_groups() {
    let (me, a, b) = ("8:orgid:me", "8:orgid:a", "8:orgid:b");
    let rid = "19:match@thread.v2";
    let chat = json!({
        "ThreadId": rid, "ThreadType":"Chat", "MatchingMembers":[{"MRI":a}],
        "ChatMembers":[{"MRI":a},{"MRI":b}], "TotalChatMembersCount":3,
    });
    let mut partial = chat.clone();
    partial["TotalChatMembersCount"] = json!(20);
    let mut named = chat.clone();
    named["Name"] = json!("Projects");
    let mut meeting = chat.clone();
    meeting["ThreadType"] = json!("Meeting");
    let results = json!({"Groups":[
        {"Type":"People","Suggestions":[{"MRI":a},{"PeopleSubtype":"PublicDistributionList","ExternalDirectoryObjectId":"list"}]},
        {"Type":"Chat","Suggestions":[partial,named,meeting]},
    ]});
    let people = rv_teams::service::people(&results, me);
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].mri, a);
    assert!(suggested_groups(&results, me).is_empty());

    let results = json!({"Groups":[{"Type":"Chat","Suggestions":[chat]}]});
    let wanted = group_members([me, b, a]).unwrap();
    assert_eq!(suggested_groups(&results, me)[&wanted], rid);
    let mut roster = json!({"id":rid,"members":[{"id":a},{"id":b},{"id":me}]});
    assert!(roster_matches(&roster, rid, &wanted));
    roster["members"][1]["id"] = json!("8:orgid:other");
    assert!(!roster_matches(&roster, rid, &wanted));
    roster["members"][1]["id"] = json!(b);
    roster["properties"] = json!({"topic":"Projects"});
    assert!(!roster_matches(&roster, rid, &wanted));
}
