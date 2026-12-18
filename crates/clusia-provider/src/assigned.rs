//! What Assigned needs beyond GitHub's `review-requested:@me` search, in one GraphQL call per
//! sync: when each request was made, the pull requests a team of the viewer's was asked to
//! review and that went to a teammate, and the ones the viewer reviewed lately.

use std::collections::{HashMap, HashSet};

use clusia_core::time::{format_day, parse_rfc3339};
use clusia_core::{Attention, MyVerdict, PrRef, PrSummary};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::github::{GitHub, ProviderError, decode};

/// Team requests and reviews older than this (by the pull request's last update) are left out.
pub const RECENT_DAYS: i64 = 14;
/// Searches for team requests, one per organization, at most this many organizations.
pub const MAX_TEAM_ORGS: usize = 5;
const REQUESTED_FIRST: usize = 50;
const RELATED_FIRST: usize = 30;

const MY_TEAMS: &str = "query MyTeams($login: String!) {
  viewer {
    organizations(first: 20) {
      nodes { login teams(first: 50, userLogins: [$login]) { nodes { slug } } }
    }
  }
}";

const FRAGMENTS: &str = "fragment Pr on PullRequest {
  number title url isDraft updatedAt headRefOid
  repository { name owner { login } }
  author { login }
  comments { totalCount }
}
fragment Requests on PullRequest {
  timelineItems(itemTypes: [REVIEW_REQUESTED_EVENT], last: 10) {
    nodes {
      ... on ReviewRequestedEvent {
        createdAt
        requestedReviewer { __typename ... on User { login } ... on Team { slug } }
      }
    }
  }
}
fragment Mine on PullRequest {
  reviews(author: $login, last: 1, states: [APPROVED, CHANGES_REQUESTED, COMMENTED, DISMISSED]) {
    nodes { state commit { oid } }
  }
}";

/// A team the viewer belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyTeam {
    pub org: String,
    pub slug: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssignedContext {
    /// When the review was last requested from the viewer or a team of theirs (RFC 3339).
    pub requested_at: HashMap<PrRef, String>,
    /// Team requests that went to a teammate, then the viewer's recent reviews.
    pub related: Vec<PrSummary>,
}

#[derive(Deserialize)]
struct Nodes<T> {
    #[serde(default = "Vec::new")]
    nodes: Vec<Option<T>>,
}

#[derive(Deserialize)]
struct RawOrg {
    login: String,
    teams: Nodes<RawTeam>,
}

#[derive(Deserialize)]
struct RawTeam {
    slug: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPr {
    number: u64,
    title: String,
    url: String,
    is_draft: bool,
    updated_at: String,
    #[serde(default)]
    head_ref_oid: String,
    repository: RawRepo,
    author: Option<RawLogin>,
    comments: RawCount,
    timeline_items: Option<Nodes<RawEvent>>,
    reviews: Option<Nodes<RawReview>>,
}

#[derive(Deserialize)]
struct RawRepo {
    name: String,
    owner: RawLogin,
}

#[derive(Deserialize)]
struct RawLogin {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCount {
    total_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawEvent {
    created_at: Option<String>,
    requested_reviewer: Option<RawReviewer>,
}

#[derive(Deserialize)]
struct RawReviewer {
    login: Option<String>,
    slug: Option<String>,
}

#[derive(Deserialize)]
struct RawReview {
    state: String,
    commit: Option<RawCommit>,
}

#[derive(Deserialize)]
struct RawCommit {
    oid: String,
}

impl RawPr {
    fn summary(&self) -> Option<PrSummary> {
        Some(PrSummary {
            pr: PrRef::new(
                &self.repository.owner.login,
                &self.repository.name,
                self.number,
            )
            .ok()?,
            title: self.title.clone(),
            author: self
                .author
                .as_ref()
                .map_or_else(|| "ghost".to_string(), |a| a.login.clone()),
            url: self.url.clone(),
            draft: self.is_draft,
            updated_at: self.updated_at.clone(),
            comments: self.comments.total_count,
            requested_at: None,
            attention: Attention::Requested,
        })
    }

    /// The latest request event whose reviewer `wanted` accepts: `(createdAt, team slug)`.
    fn latest_request(
        &self,
        wanted: impl Fn(&RawReviewer) -> bool,
    ) -> Option<(String, Option<String>)> {
        self.timeline_items
            .iter()
            .flat_map(|t| t.nodes.iter().flatten())
            .filter_map(|e| {
                let at = e.created_at.as_ref()?;
                let who = e.requested_reviewer.as_ref().filter(|r| wanted(r))?;
                Some((parse_rfc3339(at)?, at.clone(), who.slug.clone()))
            })
            .max_by_key(|(t, _, _)| *t)
            .map(|(_, at, slug)| (at, slug))
    }

    fn my_review(&self) -> Option<Attention> {
        let review = self.reviews.as_ref()?.nodes.iter().flatten().last()?;
        let verdict = MyVerdict::from_github(&review.state)?;
        let new_commits = review
            .commit
            .as_ref()
            .is_some_and(|c| !self.head_ref_oid.is_empty() && c.oid != self.head_ref_oid);
        Some(Attention::Reviewed {
            verdict,
            new_commits,
        })
    }
}

/// The pull requests of one search; ones that do not decode are skipped.
fn search_nodes(data: &Value, alias: &str) -> Vec<RawPr> {
    data.get(alias)
        .and_then(|s| s.get("nodes"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|n| serde_json::from_value(n.clone()).ok())
        .collect()
}

/// The `AssignedContext` query, its variables, and the organization each `team{i}` searches.
pub fn context_query(login: &str, teams: &[MyTeam], since: &str) -> (String, Value, Vec<String>) {
    let mut orgs: Vec<String> = Vec::new();
    for t in teams {
        if !orgs.contains(&t.org) && orgs.len() < MAX_TEAM_ORGS {
            orgs.push(t.org.clone());
        }
    }
    let open = "is:pr is:open archived:false";
    let mut vars = json!({
        "login": login,
        "requested": format!("{open} review-requested:{login} sort:updated-desc"),
        "reviewed": format!(
            "{open} reviewed-by:{login} -author:{login} -review-requested:{login} updated:>={since} sort:updated-desc"
        ),
    });
    let mut defs = String::from("$login: String!, $requested: String!, $reviewed: String!");
    let mut searches = format!(
        "  requested: search(query: $requested, type: ISSUE, first: {REQUESTED_FIRST}) {{ nodes {{ ...Pr ...Requests }} }}\n  reviewed: search(query: $reviewed, type: ISSUE, first: {RELATED_FIRST}) {{ nodes {{ ...Pr ...Mine }} }}\n"
    );
    for (i, org) in orgs.iter().enumerate() {
        defs.push_str(&format!(", $team{i}: String!"));
        searches.push_str(&format!(
            "  team{i}: search(query: $team{i}, type: ISSUE, first: {RELATED_FIRST}) {{ nodes {{ ...Pr ...Requests }} }}\n"
        ));
        vars[format!("team{i}")] = json!(format!(
            "{open} org:{org} -author:{login} -review-requested:{login} -reviewed-by:{login} updated:>={since} sort:updated-desc"
        ));
    }
    let query = format!("query AssignedContext({defs}) {{\n{searches}}}\n{FRAGMENTS}");
    (query, vars, orgs)
}

/// Reads the `AssignedContext` answer.
pub fn read_context(
    data: &Value,
    login: &str,
    teams: &[MyTeam],
    orgs: &[String],
) -> AssignedContext {
    let mine = |org: &str, slug: &str| teams.iter().any(|t| t.org == org && t.slug == slug);
    let mut out = AssignedContext::default();
    for raw in search_nodes(data, "requested") {
        let org = raw.repository.owner.login.clone();
        // Without the viewer's teams (no read:org), any team request may be theirs.
        let found = raw.latest_request(|r| match (&r.login, &r.slug) {
            (Some(user), _) => user == login,
            (None, Some(slug)) => teams.is_empty() || mine(&org, slug),
            (None, None) => false,
        });
        if let (Some(summary), Some((at, _))) = (raw.summary(), found) {
            out.requested_at.insert(summary.pr, at);
        }
    }
    let mut seen: HashSet<PrRef> = HashSet::new();
    let mut team = Vec::new();
    for (i, org) in orgs.iter().enumerate() {
        for raw in search_nodes(data, &format!("team{i}")) {
            let Some((at, Some(slug))) =
                raw.latest_request(|r| r.slug.as_deref().is_some_and(|s| mine(org, s)))
            else {
                continue;
            };
            let Some(mut summary) = raw.summary() else {
                continue;
            };
            if seen.insert(summary.pr.clone()) {
                summary.requested_at = Some(at);
                summary.attention = Attention::Team { slug };
                team.push(summary);
            }
        }
    }
    let mut reviewed = Vec::new();
    for raw in search_nodes(data, "reviewed") {
        let (Some(mut summary), Some(attention)) = (raw.summary(), raw.my_review()) else {
            continue;
        };
        if out.requested_at.contains_key(&summary.pr) || !seen.insert(summary.pr.clone()) {
            continue;
        }
        summary.attention = attention;
        reviewed.push(summary);
    }
    out.related = team;
    out.related.extend(reviewed);
    out
}

impl GitHub {
    /// The teams the viewer belongs to, asked for once per client. Without `read:org` GitHub
    /// answers with the public memberships only.
    pub async fn my_teams(&self) -> Result<Vec<MyTeam>, ProviderError> {
        self.my_teams
            .get_or_try_init(|| async {
                let login = self.viewer_login().await?;
                let data = self.graphql(MY_TEAMS, json!({ "login": login })).await?;
                let orgs: Nodes<RawOrg> = decode(
                    data.pointer("/viewer/organizations")
                        .cloned()
                        .unwrap_or(Value::Null),
                )?;
                Ok(orgs
                    .nodes
                    .into_iter()
                    .flatten()
                    .flat_map(|o| {
                        let org = o.login;
                        o.teams.nodes.into_iter().flatten().map(move |t| MyTeam {
                            org: org.clone(),
                            slug: t.slug,
                        })
                    })
                    .collect())
            })
            .await
            .cloned()
    }

    /// Request times for Assigned and the related pull requests, in one GraphQL call (plus the
    /// viewer's teams, once per client, when `include_teams`). A failure to read the teams
    /// only drops the team requests.
    pub async fn assigned_context(
        &self,
        include_teams: bool,
        now: i64,
    ) -> Result<AssignedContext, ProviderError> {
        let login = self.viewer_login().await?;
        let teams = if include_teams {
            self.my_teams().await.unwrap_or_else(|e| {
                tracing::warn!(error = %e, "could not read the viewer's teams");
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let since = format_day(now.div_euclid(86_400) - RECENT_DAYS);
        let (query, vars, orgs) = context_query(&login, &teams, &since);
        let data = self.graphql(&query, vars).await?;
        Ok(read_context(&data, &login, &teams, &orgs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Token;
    use crate::auth::TokenOrigin;
    use wiremock::matchers::{body_string_contains, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn pr(owner: &str, repo: &str, number: u64, draft: bool) -> Value {
        json!({
            "number": number, "title": format!("PR {number}"),
            "url": format!("https://github.com/{owner}/{repo}/pull/{number}"),
            "isDraft": draft, "updatedAt": "2026-12-17T10:00:00Z", "headRefOid": "head2",
            "repository": { "name": repo, "owner": { "login": owner } },
            "author": { "login": "hubot" }, "comments": { "totalCount": 1 }
        })
    }

    fn requested(mut v: Value, events: Value) -> Value {
        v["timelineItems"] = json!({ "nodes": events });
        v
    }

    fn event(at: &str, reviewer: Value) -> Value {
        json!({ "createdAt": at, "requestedReviewer": reviewer })
    }

    fn teams() -> Vec<MyTeam> {
        vec![MyTeam {
            org: "acme".into(),
            slug: "core".into(),
        }]
    }

    #[test]
    fn the_query_searches_each_organization_of_the_viewers_teams() {
        let mut t = teams();
        t.push(MyTeam {
            org: "acme".into(),
            slug: "web".into(),
        });
        t.push(MyTeam {
            org: "octo".into(),
            slug: "docs".into(),
        });
        let (query, vars, orgs) = context_query("mona", &t, "2026-12-04");
        assert_eq!(orgs, ["acme", "octo"]);
        assert!(query.contains("team1: search(query: $team1"));
        assert!(!query.contains("team2"));
        assert_eq!(
            vars["team0"],
            "is:pr is:open archived:false org:acme -author:mona -review-requested:mona -reviewed-by:mona updated:>=2026-12-04 sort:updated-desc"
        );
        assert_eq!(
            vars["reviewed"],
            "is:pr is:open archived:false reviewed-by:mona -author:mona -review-requested:mona updated:>=2026-12-04 sort:updated-desc"
        );
        let (query, _, orgs) = context_query("mona", &[], "2026-12-04");
        assert!(orgs.is_empty() && !query.contains("team0"));
    }

    #[test]
    fn requests_team_handoffs_and_my_reviews_are_read() {
        let data = json!({
            "requested": { "nodes": [
                requested(pr("acme", "widgets", 1, false), json!([
                    event("2026-12-10T09:00:00Z", json!({ "login": "mona" })),
                    event("2026-12-16T09:00:00Z", json!({ "slug": "core" })),
                    event("2026-12-17T09:00:00Z", json!({ "login": "hubot" })),
                    {}
                ])),
                requested(pr("acme", "widgets", 2, false), json!([])),
            ] },
            "team0": { "nodes": [
                requested(pr("acme", "widgets", 3, true), json!([
                    event("2026-12-15T09:00:00Z", json!({ "slug": "core" })),
                    event("2026-12-15T09:01:00Z", json!({ "login": "octo" })),
                ])),
                requested(pr("acme", "widgets", 4, false), json!([
                    event("2026-12-15T09:00:00Z", json!({ "slug": "other" })),
                ])),
            ] },
            "reviewed": { "nodes": [
                reviewed(5, json!([{ "state": "APPROVED", "commit": { "oid": "head1" } }])),
                reviewed(6, json!([{ "state": "CHANGES_REQUESTED", "commit": { "oid": "head2" } }])),
                reviewed(7, json!([])),
                {},
            ] }
        });
        let ctx = read_context(&data, "mona", &teams(), &["acme".to_string()]);
        let pr1: PrRef = "acme/widgets#1".parse().unwrap();
        assert_eq!(
            ctx.requested_at.get(&pr1).map(String::as_str),
            Some("2026-12-16T09:00:00Z"),
            "the latest request to the viewer or their team"
        );
        assert_eq!(ctx.requested_at.len(), 1, "no request event, no time");
        let related: Vec<(u64, &Attention, bool)> = ctx
            .related
            .iter()
            .map(|p| (p.pr.number, &p.attention, p.draft))
            .collect();
        assert_eq!(
            related,
            [
                (
                    3,
                    &Attention::Team {
                        slug: "core".into()
                    },
                    true
                ),
                (
                    5,
                    &Attention::Reviewed {
                        verdict: MyVerdict::Approved,
                        new_commits: true
                    },
                    false
                ),
                (
                    6,
                    &Attention::Reviewed {
                        verdict: MyVerdict::ChangesRequested,
                        new_commits: false
                    },
                    false
                ),
            ]
        );
        assert_eq!(
            ctx.related[0].requested_at.as_deref(),
            Some("2026-12-15T09:00:00Z")
        );
    }

    fn reviewed(number: u64, reviews: Value) -> Value {
        let mut v = pr("octo", "site", number, false);
        v["reviews"] = json!({ "nodes": reviews });
        v
    }

    #[tokio::test]
    async fn one_call_for_the_teams_and_one_per_sync() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/user"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "login": "mona" })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("MyTeams"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": { "viewer": {
                "organizations": { "nodes": [ { "login": "acme", "teams": { "nodes": [ { "slug": "core" } ] } } ] }
            } } })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("AssignedContext"))
            .and(body_string_contains("org:acme"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": {
                "requested": { "nodes": [] }, "reviewed": { "nodes": [] }, "team0": { "nodes": [] }
            } })))
            .expect(2)
            .mount(&server)
            .await;
        let gh = GitHub::new(&server.uri(), Token::new("tok", TokenOrigin::Pat)).unwrap();
        let now = 1_797_500_000;
        assert_eq!(
            gh.assigned_context(true, now).await.unwrap(),
            AssignedContext::default()
        );
        gh.assigned_context(true, now).await.unwrap();
    }

    #[tokio::test]
    async fn without_team_requests_the_teams_are_not_asked_for() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/user"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "login": "mona" })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("MyTeams"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("AssignedContext"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": {
                "requested": { "nodes": [] }, "reviewed": { "nodes": [] }
            } })))
            .expect(1)
            .mount(&server)
            .await;
        let gh = GitHub::new(&server.uri(), Token::new("tok", TokenOrigin::Pat)).unwrap();
        gh.assigned_context(false, 1_797_500_000).await.unwrap();
    }
}
