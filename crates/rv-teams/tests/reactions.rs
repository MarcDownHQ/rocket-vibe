use rv_teams::translate::{Directory, message, reaction_change, reaction_code, reaction_key, unknown_people};
use serde_json::{Value, json};

const ME: &str = "8:orgid:me";
const ADA: &str = "8:orgid:ada";
const BOB: &str = "8:orgid:bob";

fn raw(emotions: &[(&str, &[&str])]) -> Value {
    let emotions: Vec<Value> = emotions
        .iter()
        .map(|(key, users)| json!({"key": key, "users": users.iter().map(|m| json!({"mri": m})).collect::<Vec<_>>()}))
        .collect();
    json!({
        "id": "1792540521726", "messagetype": "RichText/Html", "content": "<p>hi</p>",
        "from": format!("https://x/v1/users/ME/contacts/{ADA}"), "originalarrivaltime": "2026-10-20T14:35:21.726Z",
        "properties": {"emotions": Value::Array(emotions).to_string()},
    })
}

fn shown(raw: &Value) -> Value {
    let directory = Directory::default();
    for (mri, name) in [(ME, "Me"), (ADA, "Sam"), (BOB, "Sam")] {
        directory.remember(mri, name);
    }
    message("19:c@thread.v2", raw, &directory)
        .unwrap()
        .reactions
        .map_or(Value::Null, |r| serde_json::from_str(&r).unwrap())
}

fn change(raw: &Value, code: &str, add: bool) -> Option<Vec<String>> {
    reaction_change(raw, code, reaction_key(code).as_deref(), ME, add)
}

#[test]
fn keys_that_draw_the_same_are_one_reaction_of_all_their_people() {
    let robots = raw(&[("coolrobot", &[ADA, BOB]), ("smilerobot", &[ME, "8:ORGID:ADA"]), ("sadrobot", &[])]);
    assert_eq!(
        shown(&robots),
        json!({":robot:": {"usernames": ["Sam", "Sam", "Me"]}}),
        "two people of one name stay two"
    );
    let toned = raw(&[("yes-tone3", &[ADA]), ("1f44d_thumbsup-tone3", &[ME]), ("like", &[BOB])]);
    assert_eq!(shown(&toned).as_object().unwrap().len(), 2, "a skin tone is its own reaction: {}", shown(&toned));
    let tenant = raw(&[("party;0-frc-d4-aa", &[ADA]), ("party;0-frc-d4-bb", &[ME])]);
    assert_eq!(shown(&tenant), json!({":party:": {"usernames": ["Sam", "Me"]}}));
}

#[test]
fn a_reaction_joins_the_key_already_on_the_message() {
    let robots = raw(&[("sadrobot", &[ADA]), ("coolrobot", &[ADA, BOB])]);
    assert_eq!(change(&robots, "robot", true), Some(vec!["coolrobot".into()]), "the key with most people");
    let tie = raw(&[("sadrobot", &[ADA]), ("coolrobot", &[BOB])]);
    assert_eq!(change(&tie, ":robot:", true), Some(vec!["sadrobot".into()]), "the first on a tie");
    assert_eq!(
        change(&raw(&[("coolrobot", &[])]), "robot", true),
        Some(vec!["smilerobot".into()]),
        "nobody left on it"
    );
    assert_eq!(change(&raw(&[("1f44d_x-tone2", &[ADA])]), "thumbsup_tone2", true), Some(vec!["1f44d_x-tone2".into()]));
    assert_eq!(change(&raw(&[("1f44d_x-tone2", &[ADA])]), "thumbsup", true), Some(vec!["like".into()]));
    let mine = raw(&[("sadrobot", &[ADA, BOB]), ("smilerobot", &[ME])]);
    assert_eq!(change(&mine, "robot", true), Some(vec![]), "already mine under another key");
}

#[test]
fn removing_a_reaction_takes_off_every_key_of_mine_that_draws_it() {
    let robots = raw(&[("sadrobot", &[ADA, ME]), ("coolrobot", &["8:ORGID:me"]), ("smilerobot", &[BOB])]);
    assert_eq!(change(&robots, "robot", false), Some(vec!["sadrobot".into(), "coolrobot".into()]));
    assert_eq!(change(&raw(&[("coolrobot", &[ADA])]), "robot", false), Some(vec!["coolrobot".into()]));
    assert_eq!(change(&raw(&[]), "robot", false), Some(vec!["smilerobot".into()]));
}

#[test]
fn a_reaction_without_a_key_of_ours_can_still_be_joined_and_left() {
    let odd = raw(&[("likeWithFaceMSER", &[ADA, ME]), ("party;0-frc-d4-bb", &[ADA])]);
    assert_eq!(change(&odd, "likeWithFaceMSER", false), Some(vec!["likeWithFaceMSER".into()]));
    assert_eq!(change(&odd, "party", true), Some(vec!["party;0-frc-d4-bb".into()]));
    assert_eq!(
        reaction_change(&odd, "fiesta", Some("party;0-frc-d4-cc"), ME, true),
        Some(vec!["party;0-frc-d4-bb".into()]),
        "a tenant shortcut names the same emoji"
    );
    assert_eq!(change(&odd, "not_an_emoji", true), None);
}

#[test]
fn following_or_acknowledging_a_message_is_no_reaction() {
    let marked = raw(&[("follow", &[ADA]), ("acks", &["8:orgid:zed"])]);
    assert_eq!(shown(&marked), Value::Null);
    assert_eq!(unknown_people(&[marked], &Directory::default(), ME), [ADA]);
}

#[test]
fn a_skin_tone_goes_on_the_person_of_a_joined_glyph() {
    let code = reaction_code("persondeveloper-tone3");
    let glyph = rv_provider::emoji::unicode(&code).unwrap_or(&code);
    assert_eq!(glyph, "\u{1F9D1}\u{1F3FD}\u{200D}\u{1F4BB}");
    assert_eq!(reaction_key(&code).as_deref(), Some("persondeveloper-tone3"));
    assert_eq!(reaction_key("thumbsup_tone2").as_deref(), Some("yes-tone2"));
}
