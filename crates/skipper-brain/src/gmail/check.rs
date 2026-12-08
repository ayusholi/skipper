//! Turning Gmail's history into "this arrived" and "that is gone".

use std::collections::HashSet;

use super::{Api, Check, Error, Mail, Message, headers};

/// Labels that put a message outside the Primary tab.
const OTHER_TABS: [&str; 4] = [
    "CATEGORY_PROMOTIONS",
    "CATEGORY_SOCIAL",
    "CATEGORY_UPDATES",
    "CATEGORY_FORUMS",
];

/// What has happened since `cursor`. With none, or one too old, start from now.
/// Any other failure returns nothing, so the same stretch is read again.
pub fn check(
    api: &dyn Api,
    cursor: Option<&str>,
    waiting: &HashSet<String>,
) -> Result<Check, Error> {
    let Some(start) = cursor else {
        return from_now(api);
    };
    let (mut added, mut touched) = (Vec::new(), Vec::new());
    let (mut seen_added, mut seen_touched) = (HashSet::new(), HashSet::new());
    let mut page = None;
    let latest = loop {
        let got = match api.history(start, page.as_deref()) {
            Err(Error::CursorExpired) => return from_now(api),
            got => got?,
        };
        added.extend(
            got.added
                .into_iter()
                .filter(|i| seen_added.insert(i.clone())),
        );
        touched.extend(
            got.touched
                .into_iter()
                .filter(|i| seen_touched.insert(i.clone())),
        );
        match got.next_page {
            Some(next) => page = Some(next),
            None => break got.history_id,
        }
    };

    let mut arrived = Vec::new();
    for id in added.iter().filter(|i| !waiting.contains(*i)) {
        if let Some(message) = api.message(id)?.filter(wanted) {
            arrived.push(Mail {
                id: message.id,
                sender: headers::sender(&message.from),
                subject: headers::subject(&message.subject),
                arrived: message.arrived,
            });
        }
    }
    let mut gone = Vec::new();
    for id in touched.into_iter().filter(|i| waiting.contains(i)) {
        if api.message(&id)?.filter(wanted).is_none() {
            gone.push(id);
        }
    }
    Ok(Check {
        arrived,
        gone,
        cursor: latest,
    })
}

fn from_now(api: &dyn Api) -> Result<Check, Error> {
    Ok(Check {
        arrived: Vec::new(),
        gone: Vec::new(),
        cursor: api.current_history_id()?,
    })
}

/// Unread, in the inbox, and on the Primary tab (or there are no tabs).
fn wanted(message: &Message) -> bool {
    let has = |label: &str| message.labels.iter().any(|l| l == label);
    has("INBOX") && has("UNREAD") && !OTHER_TABS.iter().any(|tab| has(tab))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::super::{HistoryPage, Message};
    use super::*;

    /// Gmail made of lists. `history` serves `pages` in order.
    #[derive(Default)]
    struct Fake {
        pages: Vec<HistoryPage>,
        messages: HashMap<String, Message>,
        expired: bool,
        broken: Option<&'static str>,
        asked_from: RefCell<Vec<String>>,
    }

    impl Fake {
        fn mail(mut self, id: &str, labels: &[&str]) -> Fake {
            let message = Message {
                id: id.into(),
                labels: labels.iter().map(|l| l.to_string()).collect(),
                from: format!("{id} <{id}@example.com>"),
                subject: format!("about {id}"),
                arrived: 100,
            };
            self.messages.insert(id.into(), message);
            self
        }

        fn page(mut self, added: &[&str], touched: &[&str]) -> Fake {
            let number = self.pages.len() + 1;
            if let Some(last) = self.pages.last_mut() {
                last.next_page = Some(number.to_string());
            }
            let own = |ids: &[&str]| ids.iter().map(|i| i.to_string()).collect();
            self.pages.push(HistoryPage {
                added: own(added),
                touched: own(touched),
                next_page: None,
                history_id: "200".into(),
            });
            self
        }
    }

    impl Api for Fake {
        fn current_history_id(&self) -> Result<String, Error> {
            Ok("900".into())
        }

        fn history(&self, start: &str, page: Option<&str>) -> Result<HistoryPage, Error> {
            self.asked_from.borrow_mut().push(start.into());
            if self.expired {
                return Err(Error::CursorExpired);
            }
            let index = page.map_or(0, |p| p.parse::<usize>().unwrap() - 1);
            Ok(self.pages[index].clone())
        }

        fn message(&self, id: &str) -> Result<Option<Message>, Error> {
            if self.broken == Some(id) {
                return Err(Error::Other("offline".into()));
            }
            Ok(self.messages.get(id).cloned())
        }
    }

    const NEW: &[&str] = &["INBOX", "UNREAD"];

    fn waiting(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|i| i.to_string()).collect()
    }

    fn arrived(check: &Check) -> Vec<&str> {
        check.arrived.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn no_cursor_takes_the_current_one_and_announces_nothing() {
        let gmail = Fake::default().mail("a", NEW).page(&["a"], &[]);
        let found = check(&gmail, None, &waiting(&[])).unwrap();
        assert!(found.arrived.is_empty() && found.gone.is_empty());
        assert_eq!(found.cursor, "900");
        assert!(gmail.asked_from.borrow().is_empty());
    }

    #[test]
    fn only_unread_primary_inbox_mail_arrives() {
        let mut gmail = Fake::default()
            .mail("plain", NEW)
            .mail("personal", &["INBOX", "UNREAD", "CATEGORY_PERSONAL"])
            .mail("promo", &["INBOX", "UNREAD", "CATEGORY_PROMOTIONS"])
            .mail("social", &["INBOX", "UNREAD", "CATEGORY_SOCIAL"])
            .mail("update", &["INBOX", "UNREAD", "CATEGORY_UPDATES"])
            .mail("forum", &["INBOX", "UNREAD", "CATEGORY_FORUMS"])
            .mail("read", &["INBOX"])
            .mail("sent", &["SENT", "UNREAD"]);
        let all = [
            "plain", "personal", "promo", "social", "update", "forum", "read", "sent",
        ];
        gmail = gmail.page(&all, &[]);
        let found = check(&gmail, Some("100"), &waiting(&[])).unwrap();
        assert_eq!(arrived(&found), ["plain", "personal"]);
        assert_eq!(found.cursor, "200");
        assert_eq!(found.arrived[0].sender, "plain");
        assert_eq!(found.arrived[0].subject, "about plain");
        assert_eq!(found.arrived[0].arrived, 100);
        assert_eq!(*gmail.asked_from.borrow(), ["100"]);
    }

    #[test]
    fn an_expired_cursor_starts_again() {
        let gmail = Fake {
            expired: true,
            ..Fake::default()
        };
        let found = check(&gmail, Some("1"), &waiting(&["a"])).unwrap();
        assert!(found.arrived.is_empty() && found.gone.is_empty());
        assert_eq!(found.cursor, "900");
    }

    #[test]
    fn every_page_is_read_and_ids_are_not_repeated() {
        let gmail = Fake::default()
            .mail("a", NEW)
            .mail("b", NEW)
            .page(&["a"], &["a"])
            .page(&["a", "b"], &[]);
        let found = check(&gmail, Some("1"), &waiting(&[])).unwrap();
        assert_eq!(arrived(&found), ["a", "b"]);
        assert!(found.gone.is_empty());
    }

    #[test]
    fn a_vanished_message_is_skipped() {
        let gmail = Fake::default().mail("b", NEW).page(&["deleted", "b"], &[]);
        let found = check(&gmail, Some("1"), &waiting(&[])).unwrap();
        assert_eq!(arrived(&found), ["b"]);
    }

    #[test]
    fn waiting_mail_read_or_deleted_elsewhere_is_gone() {
        let gmail = Fake::default()
            .mail("read", &["INBOX"])
            .mail("starred", &["INBOX", "UNREAD", "STARRED"])
            .page(&[], &["read", "deleted", "starred", "never-waiting"]);
        let found = check(
            &gmail,
            Some("1"),
            &waiting(&["read", "deleted", "starred", "untouched"]),
        )
        .unwrap();
        assert_eq!(found.gone, ["read", "deleted"]);
    }

    #[test]
    fn other_errors_leave_the_cursor_alone() {
        let gmail = Fake {
            broken: Some("b"),
            ..Fake::default()
        }
        .mail("a", NEW)
        .page(&["a", "b"], &[]);
        let failed = check(&gmail, Some("1"), &waiting(&[]));
        assert!(matches!(failed, Err(Error::Other(_))));
    }
}
