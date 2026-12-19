use crate::lifecycle::{is_default_recommended, lifecycle_rank};
use crate::models::{Component, FilterOptions, LifecycleStatus, SearchOutcome};

pub fn apply_filters(
    components: Vec<Component>,
    filters: &FilterOptions,
    provider_id: &str,
    provider_message: &str,
    from_cache: bool,
) -> SearchOutcome {
    let mut outcome = SearchOutcome {
        total_raw: components.len(),
        provider: provider_id.to_string(),
        provider_message: provider_message.to_string(),
        from_cache,
        ..Default::default()
    };
    let mut kept = Vec::new();
    let mut obsolete_hidden = 0usize;
    let mut advisory_hidden = 0usize;
    let mut resource_hidden = 0usize;
    let mut stock_hidden = 0usize;

    for component in components {
        let status = component.lifecycle;
        if matches!(
            status,
            LifecycleStatus::Obsolete | LifecycleStatus::Discontinued
        ) && !filters.include_obsolete
        {
            obsolete_hidden += 1;
            continue;
        }
        if filters.active_only && !is_default_recommended(status) {
            advisory_hidden += 1;
            continue;
        }
        if !meets_resources(&component, filters) {
            resource_hidden += 1;
            continue;
        }
        if filters.require_stock && !component.stock.map(|s| s > 0).unwrap_or(false) {
            stock_hidden += 1;
            continue;
        }
        kept.push(component);
    }

    if obsolete_hidden > 0 {
        outcome.hidden_notices.push(format!(
            "{obsolete_hidden} resultado(s) obsoleto(s) o descatalogado(s) oculto(s); \
             marca «Incluir obsoletos/descatalogados» para verlos."
        ));
    }
    if advisory_hidden > 0 {
        outcome.hidden_notices.push(format!(
            "{advisory_hidden} resultado(s) NRND/EOL/última compra/estado desconocido oculto(s) por «Solo activos»; \
             desmarca esa opción para revisarlos con advertencia."
        ));
    }
    if resource_hidden > 0 {
        outcome.hidden_notices.push(format!(
            "{resource_hidden} resultado(s) oculto(s) por no cumplir los recursos exigidos."
        ));
    }
    if stock_hidden > 0 {
        outcome.hidden_notices.push(format!(
            "{stock_hidden} resultado(s) oculto(s) por no tener stock en Mouser."
        ));
    }
    outcome.results = sort_components(kept, &filters.sort_by);
    outcome
}

fn meets_resources(component: &Component, filters: &FilterOptions) -> bool {
    for resource in &filters.required_resources {
        match resource.as_str() {
            "datasheet" if !component.has_datasheet() => return false,
            "symbol" if !component.has_symbol => return false,
            "footprint" if !component.has_footprint => return false,
            "3d_model" if !component.has_3d_model => return false,
            _ => {}
        }
    }
    true
}

pub fn sort_components(mut components: Vec<Component>, sort_by: &str) -> Vec<Component> {
    match sort_by {
        "lifecycle" => components.sort_by(|a, b| {
            lifecycle_rank(a.lifecycle)
                .cmp(&lifecycle_rank(b.lifecycle))
                .then_with(|| b.stock.unwrap_or(-1).cmp(&a.stock.unwrap_or(-1)))
                .then_with(|| a.mpn.to_lowercase().cmp(&b.mpn.to_lowercase()))
        }),
        "availability" => components.sort_by(|a, b| {
            let a_has = a.stock.map(|s| s > 0).unwrap_or(false);
            let b_has = b.stock.map(|s| s > 0).unwrap_or(false);
            b_has
                .cmp(&a_has)
                .then_with(|| b.stock.unwrap_or(-1).cmp(&a.stock.unwrap_or(-1)))
                .then_with(|| lifecycle_rank(a.lifecycle).cmp(&lifecycle_rank(b.lifecycle)))
        }),
        "resources" => {
            let score = |c: &Component| -> i32 {
                i32::from(c.has_3d_model) * 8
                    + i32::from(c.has_footprint) * 4
                    + i32::from(c.has_symbol) * 2
                    + i32::from(c.has_datasheet())
            };
            components.sort_by(|a, b| {
                score(b)
                    .cmp(&score(a))
                    .then_with(|| lifecycle_rank(a.lifecycle).cmp(&lifecycle_rank(b.lifecycle)))
                    .then_with(|| b.stock.unwrap_or(-1).cmp(&a.stock.unwrap_or(-1)))
            });
        }
        _ => {}
    }
    components
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LifecycleStatus;

    fn comp(mpn: &str, lifecycle: LifecycleStatus, stock: Option<i64>, has_3d: bool) -> Component {
        Component {
            mpn: mpn.to_string(),
            lifecycle,
            stock,
            has_3d_model: has_3d,
            datasheet_url: "https://example.test/ds.pdf".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn default_filters_hide_obsolete_and_advisory() {
        let components = vec![
            comp("ACTIVE1", LifecycleStatus::Active, Some(5), false),
            comp("NRND1", LifecycleStatus::Nrnd, Some(5), false),
            comp("OBS1", LifecycleStatus::Obsolete, Some(5), false),
            comp("UNK1", LifecycleStatus::Unknown, Some(5), false),
        ];
        let outcome = apply_filters(
            components.clone(),
            &FilterOptions::default(),
            "mouser",
            "",
            false,
        );
        assert_eq!(outcome.results.len(), 1);
        assert_eq!(outcome.results[0].mpn, "ACTIVE1");
        assert_eq!(outcome.hidden_notices.len(), 2);

        let relaxed = FilterOptions {
            active_only: false,
            ..Default::default()
        };
        let outcome = apply_filters(components.clone(), &relaxed, "mouser", "", false);
        assert_eq!(outcome.results.len(), 3);

        let all = FilterOptions {
            active_only: false,
            include_obsolete: true,
            ..Default::default()
        };
        let outcome = apply_filters(components, &all, "mouser", "", false);
        assert_eq!(outcome.results.len(), 4);
    }

    #[test]
    fn sorting_by_resources_prefers_3d() {
        let components = vec![
            comp("A", LifecycleStatus::Active, Some(1), false),
            comp("B", LifecycleStatus::Active, Some(1), true),
        ];
        let sorted = sort_components(components, "resources");
        assert_eq!(sorted[0].mpn, "B");
    }
}
