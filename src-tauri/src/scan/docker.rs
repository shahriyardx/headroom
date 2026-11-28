use crate::model::{Action, Item, Reason, Risk};
use crate::util::{on_path, output, parse_docker_size};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct DfRow {
    #[serde(rename = "Type")]
    kind: String,
    active: String,
    reclaimable: String,
    total_count: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Verbose {
    #[serde(default)]
    volumes: Option<Vec<Volume>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Volume {
    name: String,
    links: String,
    size: String,
    #[serde(default)]
    labels: String,
}

fn run(args: &[&str]) -> Action {
    Action::Run("docker".into(), args.iter().map(|s| s.to_string()).collect())
}

/// Lines of `docker system df --format '{{json .}}'`.
pub fn parse_rows(text: &str) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let r: DfRow = serde_json::from_str(line).map_err(|e| format!("Unexpected docker output: {e}"))?;
        let size = parse_docker_size(&r.reclaimable);
        if size == 0 {
            continue;
        }
        match r.kind.as_str() {
            "Build Cache" => items.push(
                Item::new("docker", "docker_build", "Docker build cache", size, Risk::Safe, run(&["builder", "prune", "-af"]))
                    .meta(format!("{} entries", r.total_count))
                    .why(vec![Reason::ok("Docker rebuilds these layers on the next build")]),
            ),
            "Images" => {
                let total: u64 = r.total_count.parse().unwrap_or(0);
                let active: u64 = r.active.parse().unwrap_or(0);
                items.push(
                    Item::new("docker", "docker_images", "Unused Docker images", size, Risk::Safe, run(&["image", "prune", "-af"]))
                        .meta(format!("{} of {} images", total.saturating_sub(active), total))
                        .why(vec![
                            Reason::ok("No container uses these images"),
                            Reason::ok("Docker pulls or builds them again when needed"),
                        ]),
                );
            }
            _ => {}
        }
    }
    Ok(items)
}

/// `docker system df -v --format '{{json .}}'`: one item per volume no container uses.
pub fn parse_volumes(text: &str) -> Result<Vec<Item>, String> {
    let v: Verbose = serde_json::from_str(text).map_err(|e| format!("Unexpected docker output: {e}"))?;
    let mut items: Vec<Item> = v
        .volumes
        .unwrap_or_default()
        .into_iter()
        .filter(|vol| vol.links == "0")
        .filter_map(|vol| {
            let size = parse_docker_size(&vol.size);
            if size == 0 {
                return None;
            }
            let project = vol
                .labels
                .split(',')
                .find_map(|l| l.strip_prefix("com.docker.compose.project="))
                .map(|p| format!("Compose project {p}"))
                .unwrap_or_else(|| "Anonymous volume".into());
            Some(
                Item::new("docker", "docker_volumes", vol.name.clone(), size, Risk::Careful, run(&["volume", "rm", &vol.name]))
                    .meta(project)
                    .why(vec![Reason::bad("May hold database data"), Reason::ok("No container uses it right now")]),
            )
        })
        .collect();
    items.sort_by(|a, b| b.size.cmp(&a.size));
    Ok(items)
}

pub fn scan_docker() -> Result<Vec<Item>, String> {
    if !on_path("docker") {
        return Ok(vec![]);
    }
    if output("docker", &["info", "--format", "{{.ServerVersion}}"]).is_none() {
        return Err("Docker is not running".into());
    }
    let rows = output("docker", &["system", "df", "--format", "{{json .}}"]).ok_or("docker system df failed")?;
    let mut items = parse_rows(&rows)?;
    let verbose = output("docker", &["system", "df", "-v", "--format", "{{json .}}"]).ok_or("docker system df -v failed")?;
    items.extend(parse_volumes(&verbose)?);
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DF: &str = r#"{"Active":"11","Reclaimable":"10.44GB (63%)","Size":"16.34GB","TotalCount":"47","Type":"Images"}
{"Active":"8","Reclaimable":"8.192kB (33%)","Size":"24.58kB","TotalCount":"16","Type":"Containers"}
{"Active":"17","Reclaimable":"59.2GB (81%)","Size":"72.95GB","TotalCount":"334","Type":"Local Volumes"}
{"Active":"0","Reclaimable":"34.85GB","Size":"38.5GB","TotalCount":"249","Type":"Build Cache"}"#;

    #[test]
    fn reads_build_cache_and_images() {
        let items = parse_rows(DF).unwrap();
        assert_eq!(items.len(), 2);
        let build = items.iter().find(|i| i.group == "docker_build").unwrap();
        assert_eq!(build.size, 34_850_000_000);
        assert_eq!(build.meta.as_deref(), Some("249 entries"));
        assert_eq!(build.action, Action::Run("docker".into(), vec!["builder".into(), "prune".into(), "-af".into()]));
        let images = items.iter().find(|i| i.group == "docker_images").unwrap();
        assert_eq!(images.size, 10_440_000_000);
        assert_eq!(images.meta.as_deref(), Some("36 of 47 images"));
        assert!(images.selected);
    }

    #[test]
    fn rejects_unexpected_output() {
        assert!(parse_rows("not json").is_err());
        assert!(parse_volumes("not json").is_err());
    }

    #[test]
    fn lists_only_unattached_non_empty_volumes() {
        let v = r#"{"Images":[],"Volumes":[
            {"Name":"db","Links":"0","Size":"1.5GB","Labels":"com.docker.compose.project=shop,com.docker.compose.volume=db"},
            {"Name":"used","Links":"1","Size":"2GB","Labels":""},
            {"Name":"empty","Links":"0","Size":"0B"}],"BuildCache":[]}"#;
        let items = parse_volumes(v).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "db");
        assert_eq!(items[0].risk, Risk::Careful);
        assert!(!items[0].selected);
        assert_eq!(items[0].meta.as_deref(), Some("Compose project shop"));
        assert_eq!(items[0].action, Action::Run("docker".into(), vec!["volume".into(), "rm".into(), "db".into()]));
    }

    #[test]
    fn null_volumes_is_empty() {
        assert!(parse_volumes(r#"{"Volumes":null}"#).unwrap().is_empty());
    }
}
