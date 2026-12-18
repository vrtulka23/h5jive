use super::*;
use dear_app::imgui::MouseButton;
use std::path::Path;

struct SourceIndex {
    products: Vec<Product>,
    fields: ProductFields,
    display_paths: HashMap<usize, String>,
    error: Option<String>,
    scan_progress: ScanProgress,
    scan_job: ProgressJob<(), Vec<Product>, ScanProgress>,
    cache_write_job: BackgroundJob<(), ()>,
    cache_dirty: bool,
    available: Option<bool>,
    availability_job: BackgroundJob<(), bool>,
    last_availability_check: Option<std::time::Instant>,
    metadata_job: BackgroundJob<String, [String; 5]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum BrowserLoadingTask {
    Scan(usize),
    Metadata(usize),
}

impl BrowserLoadingTask {
    pub(in crate::app) fn id(self) -> String {
        let (kind, source) = match self {
            Self::Scan(source) => ("scan", source),
            Self::Metadata(source) => ("metadata", source),
        };
        format!("browser-{kind}-{source}")
    }
}

fn normalized_identity(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn product_level(source: &DatasetSource) -> Option<&'static str> {
    let identity = normalized_identity(&format!(
        "{} {} {}",
        source.name,
        source.format,
        source.tags.join(" ")
    ));
    [
        ("l1a", "Level 1A"),
        ("l1b", "Level 1B"),
        ("l1c", "Level 1C"),
        ("l2", "Level 2"),
        ("l3", "Level 3"),
    ]
    .into_iter()
    .find_map(|(needle, label)| identity.contains(needle).then_some(label))
}

fn display_identity_pattern(value: &str) -> Option<String> {
    let mut values = Vec::new();
    for part in value.split(',') {
        let words = part
            .split_whitespace()
            .filter(|word| !word.contains('?') && !word.contains('*'))
            .collect::<Vec<_>>()
            .join(" ");
        if !words.is_empty() && !values.contains(&words) {
            values.push(words);
        }
    }
    (!values.is_empty()).then(|| values.join(", "))
}

fn display_product_type(value: &str) -> Option<String> {
    let normalized = value.replace('_', " ");
    let words = normalized
        .split_whitespace()
        .filter(|word| !word.contains('?') && !word.contains('*'))
        .collect::<Vec<_>>();
    (!words.is_empty()).then(|| words.join(" "))
}

fn source_facts(source: &DatasetSource) -> Vec<String> {
    let level = product_level(source);
    let platform = display_identity_pattern(&source.platform);
    let sensor = display_identity_pattern(&source.sensor);
    let product_type = display_product_type(&source.product_type);
    let identity = normalized_identity(&format!(
        "{} {} {} {} {} {}",
        source.name,
        source.format,
        level.unwrap_or_default(),
        source.platform,
        source.sensor,
        source.product_type
    ));
    let mut facts = Vec::new();
    if let Some(level) = level {
        facts.push(level.to_owned());
    }
    if let Some(platform) = platform {
        facts.push(platform);
    }
    if let Some(sensor) = sensor {
        facts.push(sensor);
    }
    if let Some(product_type) = product_type {
        facts.push(product_type);
    }
    if !source.version.trim().is_empty() {
        facts.push(format!("Version {}", source.version.trim()));
    }
    for tag in &source.tags {
        if facts.len() >= 6 {
            break;
        }
        let tag_identity = normalized_identity(tag);
        if tag_identity.len() >= 2 && !identity.contains(&tag_identity) {
            facts.push(format!("#{tag}"));
        }
    }
    facts
}

const EMPTY_FILE_SLOT_HINT: &str = "Select a product to assign it to file A or B.";

fn scan_task_label(found: usize) -> String {
    let noun = if found == 1 { "product" } else { "products" };
    format!("index ({found} {noun} found)")
}

fn file_slot_summary(label: &str, path: Option<&Path>) -> String {
    match path {
        Some(path) => format!("File {label}: {}", display_path(path)),
        None => format!("File {label}: {EMPTY_FILE_SLOT_HINT}"),
    }
}

fn product_columns(fields: ProductFields) -> Vec<ProductColumn> {
    ProductColumn::ALL
        .into_iter()
        .filter(|column| column.available(fields))
        .collect()
}

fn product_column_header(column: ProductColumn) -> (&'static str, f32) {
    match column {
        ProductColumn::Name => ("File name", 360.0),
        ProductColumn::Path => ("Path", 250.0),
        ProductColumn::Date => ("Date", 100.0),
        ProductColumn::Time => ("Time", 90.0),
        ProductColumn::Orbit => ("Orbit", 80.0),
        ProductColumn::Index => ("Index", 80.0),
        ProductColumn::Size => ("Size", 85.0),
    }
}

pub(in crate::app) struct DatasetBrowser {
    persist_cache: bool,
    sources: Vec<SourceIndex>,
    products_revision: u64,
    selected_source: usize,
    selected_product: Option<String>,
    search: String,
    date_search: String,
    time_search: String,
    orbit_search: String,
    index_search: String,
    tag_search: String,
    tag_choice: usize,
    tags: Vec<String>,
    filtered: Vec<usize>,
    sort_column: ProductColumn,
    sort_descending: bool,
    dirty: bool,
    product_footer_height: f32,
    source_panel_width: Option<f32>,
}

impl DatasetBrowser {
    /// Shared read-only view of the Browser's indexed products.
    pub fn products(&self, source_index: usize) -> &[Product] {
        self.sources
            .get(source_index)
            .map_or(&[], |source| &source.products)
    }
    pub fn products_revision(&self) -> u64 {
        self.products_revision
    }

    pub(in crate::app) fn select_snapshot_source(&mut self, source: usize) {
        if self.selected_source != source {
            self.selected_source = source;
            self.selected_product = None;
            self.dirty = true;
        }
        if self.selected_product.is_none() {
            self.selected_product = self
                .products(source)
                .first()
                .map(|product| product.relative_path.clone());
        }
    }

    pub(in crate::app) fn snapshot_ready(&self, source: usize) -> bool {
        self.selected_source == source
            && self.selected_product.is_some()
            && self.sources.get(source).is_some_and(|index| {
                !index.scan_job.is_busy()
                    && !index.metadata_job.is_busy()
                    && index.error.is_none()
                    && !index.products.is_empty()
            })
    }

    pub fn new(sources: &[DatasetSource]) -> Self {
        Self::with_cache(sources, true)
    }

    pub(in crate::app) fn transient(sources: &[DatasetSource]) -> Self {
        Self::with_cache(sources, false)
    }

    fn with_cache(sources: &[DatasetSource], persist_cache: bool) -> Self {
        let mut tags: Vec<String> = sources
            .iter()
            .flat_map(|source| source.tags.iter().cloned())
            .collect();
        tags.sort();
        tags.dedup();
        tags.insert(0, "All tags".into());
        let indexes = sources
            .iter()
            .map(|source| {
                let cached = persist_cache.then(|| read_cache(source)).flatten();
                SourceIndex {
                    products: cached.unwrap_or_default(),
                    fields: source.path_fields,
                    display_paths: HashMap::new(),
                    error: None,
                    scan_progress: ScanProgress::default(),
                    scan_job: ProgressJob::default(),
                    cache_write_job: BackgroundJob::default(),
                    cache_dirty: false,
                    available: None,
                    availability_job: BackgroundJob::default(),
                    last_availability_check: None,
                    metadata_job: BackgroundJob::default(),
                }
            })
            .collect();
        Self {
            persist_cache,
            sources: indexes,
            products_revision: 0,
            selected_source: 0,
            selected_product: None,
            search: String::new(),
            date_search: String::new(),
            time_search: String::new(),
            orbit_search: String::new(),
            index_search: String::new(),
            tag_search: String::new(),
            tag_choice: 0,
            tags,
            filtered: Vec::new(),
            sort_column: ProductColumn::Name,
            sort_descending: false,
            dirty: true,
            product_footer_height: 150.0,
            source_panel_width: None,
        }
    }

    pub fn active_tasks(&self) -> Vec<BrowserLoadingTask> {
        let mut tasks = Vec::new();
        for (source, index) in self.sources.iter().enumerate() {
            if index.scan_job.is_busy() {
                tasks.push(BrowserLoadingTask::Scan(source));
            }
            if index.metadata_job.is_busy() {
                tasks.push(BrowserLoadingTask::Metadata(source));
            }
        }
        tasks
    }

    pub fn task_label(&self, task: BrowserLoadingTask) -> String {
        match task {
            BrowserLoadingTask::Scan(source) => {
                let found = self
                    .sources
                    .get(source)
                    .map_or(0, |index| index.scan_progress.found);
                format!("Loading {}", scan_task_label(found))
            }
            BrowserLoadingTask::Metadata(_) => "Loading product metadata".to_owned(),
        }
    }

    /// Aggregate source availability checks and index cache writes. These run
    /// automatically, so they must not create one bubble per source.
    pub fn background_task_label(&self) -> Option<String> {
        let tasks = self
            .sources
            .iter()
            .filter(|index| index.availability_job.is_busy() || index.cache_write_job.is_busy())
            .count();
        (tasks > 0).then(|| {
            format!(
                "Background index maintenance ({} task{})",
                tasks,
                if tasks == 1 { "" } else { "s" }
            )
        })
    }

    pub fn cancel_task(&mut self, task: BrowserLoadingTask) {
        match task {
            BrowserLoadingTask::Scan(source) => {
                if let Some(index) = self.sources.get_mut(source) {
                    index.scan_job.cancel();
                    index.scan_progress = ScanProgress::default();
                }
            }
            BrowserLoadingTask::Metadata(source) => {
                if let Some(index) = self.sources.get_mut(source) {
                    index.metadata_job.cancel();
                }
            }
        }
    }

    pub fn poll(&mut self, sources: &[DatasetSource], notices: &mut NoticeCenter) {
        for (number, (index, config)) in self.sources.iter_mut().zip(sources).enumerate() {
            if let Some((relative, result)) = index
                .metadata_job
                .poll("Metadata reader stopped unexpectedly.")
            {
                match result {
                    Ok(fields) => {
                        if let Some(product) = index
                            .products
                            .iter_mut()
                            .find(|product| product.relative_path == relative)
                        {
                            for (current, value) in [
                                &mut product.year,
                                &mut product.month,
                                &mut product.day,
                                &mut product.orbit,
                                &mut product.time,
                            ]
                            .into_iter()
                            .zip(fields)
                            {
                                if current.is_empty() {
                                    *current = value;
                                }
                            }
                            index.cache_dirty = true;
                            self.dirty = true;
                            self.products_revision = self.products_revision.wrapping_add(1);
                        }
                        notices.info("Product metadata read.");
                    }
                    Err(error) => {
                        notices.error(format!("Could not read product metadata: {error}"));
                    }
                }
            }
            if let Some((_, result)) = index
                .availability_job
                .poll("Dataset source availability check stopped unexpectedly.")
            {
                match result {
                    Ok(available) => index.available = Some(available),
                    Err(error) => notices.warning(error),
                }
            }
            if !index.availability_job.is_busy()
                && index
                    .last_availability_check
                    .is_none_or(|time| time.elapsed().as_secs() >= 10)
            {
                let root = config.root.clone();
                index.availability_job.start((), move |_| Ok(root.is_dir()));
                index.last_availability_check = Some(std::time::Instant::now());
            }
            loop {
                match index
                    .scan_job
                    .poll("Dataset index scan stopped unexpectedly.")
                {
                    Some((_, JobEvent::Progress(progress))) => index.scan_progress = progress,
                    Some((_, JobEvent::Finished(result))) => {
                        match result {
                            Ok(products) => {
                                index.products = products;
                                index.display_paths.clear();
                                self.products_revision = self.products_revision.wrapping_add(1);
                                index.error = None;
                                index.cache_dirty = true;
                                if number == self.selected_source
                                    && self.selected_product.as_ref().is_some_and(|selected| {
                                        !index
                                            .products
                                            .iter()
                                            .any(|product| &product.relative_path == selected)
                                    })
                                {
                                    self.selected_product = None;
                                }
                                self.dirty = true;
                            }
                            Err(error) => {
                                notices.error(format!("Index scan failed: {error}"));
                                index.error = Some(error);
                            }
                        }
                        break;
                    }
                    None => break,
                }
            }
            if let Some((_, result)) = index
                .cache_write_job
                .poll("Dataset index cache writer stopped unexpectedly.")
            {
                if let Err(error) = result {
                    notices.error(format!("Could not save dataset index cache: {error}"));
                }
            }
            if self.persist_cache && index.cache_dirty && !index.cache_write_job.is_busy() {
                let config = config.clone();
                let products = index.products.clone();
                index
                    .cache_write_job
                    .start((), move |_| write_cache(&config, &products));
                index.cache_dirty = false;
            }
        }
    }

    pub fn refresh(&mut self, source_number: usize, source: &DatasetSource) {
        let Some(index) = self.sources.get_mut(source_number) else {
            return;
        };
        if index.scan_job.is_busy() {
            return;
        }
        let source = source.clone();
        index.scan_job.start((), move |cancelled, progress| {
            let report = |progress_update| {
                let _ = progress(progress_update);
            };
            scan_source(&source, cancelled, &report)
        });
        index.scan_progress = ScanProgress::default();
        index.error = None;
    }

    fn read_selected_metadata(
        &mut self,
        source_number: usize,
        source: &DatasetSource,
        relative: String,
    ) {
        let index = &mut self.sources[source_number];
        if index.metadata_job.is_busy() {
            return;
        }
        let path = source.root.join(&relative);
        index
            .metadata_job
            .start(relative, move |_| read_product_metadata(&path));
    }

    fn rebuild_visible(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(source) = self.sources.get(self.selected_source) else {
            return;
        };
        if !self.sort_column.available(source.fields) {
            self.sort_column = ProductColumn::Name;
            self.sort_descending = false;
        }
        self.filtered = matching_products(
            &source.products,
            source.fields,
            ProductQuery {
                name: &self.search,
                date: &self.date_search,
                time: &self.time_search,
                orbit: &self.orbit_search,
                index: &self.index_search,
            },
            self.sort_column,
            self.sort_descending,
        );
    }

    fn draw_product_filters(&mut self, ui: &Ui, fields: ProductFields, tutorial_tips: bool) {
        let filters: Vec<_> = [
            ProductColumn::Date,
            ProductColumn::Time,
            ProductColumn::Orbit,
            ProductColumn::Index,
        ]
        .into_iter()
        .filter(|column| column.available(fields))
        .collect();
        if !filters.is_empty() {
            if let Some(_filters) = ui.begin_table("##product_search_filters", filters.len()) {
                ui.table_next_row();
                for column in filters {
                    ui.table_next_column();
                    ui.set_next_item_width(-1.0);
                    let (id, value, hint, tip) = match column {
                        ProductColumn::Date => (
                            "##product_date_search", &mut self.date_search,
                            match fields.date {
                                Some(DatePrecision::Year) => "Date (YYYY/**/**)",
                                Some(DatePrecision::Month) => "Date (YYYY/MM/**)",
                                _ => "Date (YYYY/MM/DD)",
                            },
                            "Use YYYY/MM/DD with * for any digit, or start - stop.\nExample: ****/07/** - ****/08/**.\nMore examples: Help > Help for current section.",
                        ),
                        ProductColumn::Orbit => ("##product_orbit_search", &mut self.orbit_search, "Orbit", "Search an orbit number/prefix or inclusive range, such as 100-200.\nMore examples: Help > Help for current section."),
                        ProductColumn::Time => (
                            "##product_time_search", &mut self.time_search,
                            match fields.time {
                                Some(TimePrecision::Hour) => "Time (HH:**:**)",
                                Some(TimePrecision::Minute) => "Time (HH:MM:**)",
                                _ => "Time (HH:MM:SS)",
                            },
                            "Use HH:MM:SS with * for any digit, or start - stop.\nExample: 08:**:** - 10:**:**.\nMore examples: Help > Help for current section.",
                        ),
                        ProductColumn::Index => ("##product_index_search", &mut self.index_search, "Index", "Search an index number/prefix or inclusive range, such as 100-200.\nMore examples: Help > Help for current section."),
                        _ => unreachable!(),
                    };
                    if ui.input_text(id, value).hint(hint).build() {
                        self.dirty = true;
                        self.selected_product = None;
                    }
                    item_tip(ui, tutorial_tips, tip, "Clear this field to include all values.\nMetadata filters combine with the name/path search.");
                }
            }
        }
        for (column, input) in [
            (ProductColumn::Date, self.date_search.as_str()),
            (ProductColumn::Time, self.time_search.as_str()),
            (ProductColumn::Orbit, self.orbit_search.as_str()),
            (ProductColumn::Index, self.index_search.as_str()),
        ] {
            if column.available(fields) {
                if let Err(error) = ProductFilter::parse(column, input) {
                    ui.text_disabled(format!("{}: {error}", product_column_header(column).0));
                }
            }
        }
    }

    pub fn draw(
        &mut self,
        ui: &Ui,
        sources: &[DatasetSource],
        file_paths: [Option<&Path>; 2],
        pending_b: Option<&Path>,
        settings: &Settings,
        height: f32,
    ) -> Option<(usize, PathBuf)> {
        if sources.is_empty() {
            empty_state(ui, &settings.palette, "No datasets are registered in DIPL.");
            return None;
        }
        let palette = &settings.palette;
        let tutorial_tips = settings.tutorial_tips;
        let usable = (ui.content_region_avail()[0] - settings.splitter_width).max(2.0);
        let minimum = settings.sidebar_min_width.min(usable * 0.5);
        let product_minimum = settings.viewer_min_width.min(usable * 0.5);
        let maximum = settings
            .sidebar_max_width
            .min(usable - product_minimum)
            .max(minimum);
        let source_width = self
            .source_panel_width
            .unwrap_or(settings.sidebar_width)
            .clamp(minimum, maximum);
        self.source_panel_width = Some(source_width);
        let mut open = None;
        let mut any_visible = false;
        let source_surface = palette.background;
        let product_surface = palette.background;
        let _source_padding = ui.push_style_var(StyleVar::WindowPadding(BROWSER_PANEL_PADDING));
        let _source_spacing = ui.push_style_var(StyleVar::ItemSpacing(ITEM_SPACING));
        ui.child_window("##dataset_sources")
            .size([source_width, height])
            .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
            .build(ui, || {
                ui.set_next_item_width(-1.0);
                ui.combo_simple_string("##dataset_tag_group", &mut self.tag_choice, &self.tags);
                item_tip(
                    ui,
                    tutorial_tips,
                    "",
                    "Choose a tag to narrow the source list.",
                );
                ui.set_next_item_width(-1.0);
                ui.input_text("##dataset_tag_search", &mut self.tag_search)
                    .hint("Search tags")
                    .build();
                item_tip(
                    ui,
                    tutorial_tips,
                    "",
                    "Type part of a tag to find matching sources.",
                );
                ui.separator();
                let selected_tag = self
                    .tags
                    .get(self.tag_choice)
                    .filter(|_| self.tag_choice > 0)
                    .map(String::as_str);
                let tag_query = self.tag_search.trim().to_ascii_lowercase();
                let visible =
                    |source: &DatasetSource| source_matches_tags(source, selected_tag, &tag_query);
                if !visible(&sources[self.selected_source]) {
                    if let Some(first) = sources.iter().position(visible) {
                        self.selected_source = first;
                        self.selected_product = None;
                        self.dirty = true;
                    }
                }
                for (number, source) in sources.iter().enumerate() {
                    if !visible(source) {
                        continue;
                    }
                    any_visible = true;
                    let count = self.sources[number].products.len();
                    let (color, tooltip) = match self.sources[number].available {
                        Some(true) => ([0.25, 0.78, 0.38, 1.0], "Dataset directory available"),
                        Some(false) => ([0.9, 0.3, 0.28, 1.0], "Dataset directory unavailable"),
                        None => ([0.65, 0.65, 0.65, 1.0], "Checking dataset directory"),
                    };
                    let selected = self.selected_source == number;
                    let clicked = ui.invisible_button(
                        format!("##source_{number}"),
                        [ui.content_region_avail()[0], ui.frame_height().max(30.0)],
                    );
                    let min = ui.item_rect_min();
                    let max = ui.item_rect_max();
                    let hovered = ui.is_item_hovered();
                    let background = if selected {
                        mix_color(source_surface, palette.accent, 0.30)
                    } else if hovered {
                        mix_color(source_surface, palette.text, 0.10)
                    } else {
                        source_surface
                    };
                    let draw = ui.get_window_draw_list();
                    draw.add_rect(min, max, background)
                        .filled(true)
                        .rounding(3.0)
                        .build();
                    if selected {
                        draw.add_rect(min, [min[0] + 3.0, max[1]], palette.accent)
                            .filled(true)
                            .build();
                    }
                    let center_y = (min[1] + max[1]) * 0.5;
                    draw.add_circle([min[0] + 14.0, center_y], 4.5, color)
                        .filled(true)
                        .build();
                    let count_text = count.to_string();
                    let text_y = center_y - ui.text_line_height() * 0.5;
                    let count_width = ui.calc_text_size(&count_text)[0];
                    draw.add_text(
                        [max[0] - count_width - 10.0, text_y],
                        palette.muted,
                        &count_text,
                    );
                    draw.with_clip_rect(
                        [min[0] + 24.0, min[1]],
                        [max[0] - count_width - 16.0, max[1]],
                        || {
                            draw.add_text([min[0] + 24.0, text_y], palette.text, &source.name);
                        },
                    );
                    if hovered {
                        item_tip(
                            ui,
                            tutorial_tips,
                            &format!("{} | {count} products | {tooltip}", source.name),
                            "Click to browse this source's products.",
                        );
                    }
                    if clicked {
                        self.selected_source = number;
                        self.selected_product = None;
                        self.dirty = true;
                    }
                }
            });
        drop(_source_spacing);
        drop(_source_padding);
        ui.same_line_with_spacing(0.0, 0.0);
        let delta = draw_splitter(
            ui,
            "##dataset_products_splitter",
            [settings.splitter_width, height],
            true,
            palette,
        );
        if delta != 0.0 {
            self.source_panel_width = Some((source_width + delta).clamp(minimum, maximum));
        }
        item_tip(
            ui,
            tutorial_tips,
            "Drag left or right to resize the dataset and product panels.",
            "Widen the dataset list to read source names, or give more space to the products.",
        );
        ui.same_line_with_spacing(0.0, 0.0);
        let _product_padding = ui.push_style_var(StyleVar::WindowPadding(BROWSER_PANEL_PADDING));
        let _product_spacing = ui.push_style_var(StyleVar::ItemSpacing(ITEM_SPACING));
        ui.child_window("##dataset_products")
            .size([usable - source_width, height])
            .child_flags(ChildFlags::ALWAYS_USE_WINDOW_PADDING)
            .build(ui, || {
                if !any_visible {
                    empty_state(ui, &settings.palette, "No datasets match the selected tags.");
                    return;
                }
                let source_number = self.selected_source;
                let source = &sources[source_number];
                let fields = source.path_fields;
                let columns = product_columns(fields);
                let index = &self.sources[source_number];
                ui.text(&source.name);
                item_plain_tip(
                    ui,
                    &format!(
                        "Source ID: {}\nFormat: {}\nTags: {}",
                        source.id,
                        source.format,
                        source.tags.join(", ")
                    ),
                );
                ui.same_line();
                ui.text_disabled(format!("{} products", index.products.len()));
                let facts = source_facts(source);
                if !facts.is_empty() {
                    let _muted = ui.push_style_color(StyleColor::Text, palette.muted);
                    ui.text_wrapped(facts.join("  ·  "));
                }
                let _muted = ui.push_style_color(StyleColor::Text, palette.muted);
                if tutorial_hint(
                    ui,
                    palette,
                    tutorial_tips,
                    "See Help > DIPL overrides for instructions on changing this dataset path.",
                ) {
                    ui.same_line_with_spacing(0.0, COMPACT_ITEM_SPACING[0]);
                }
                ui.text_wrapped(display_path(&source.root));
                if let Some(path) = pending_b {
                    ui.text_wrapped(format!(
                        "File B queued until file A loads: {}",
                        display_path(path)
                    ));
                }
                if self.sources[source_number].available == Some(false) {
                    ui.text_colored(
                        [0.9, 0.3, 0.28, 1.0],
                        "Dataset directory unavailable; cached index remains visible.",
                    );
                }
                ui.spacing();
                if self.sources[source_number].scan_job.is_busy() {
                    if ui.button("Cancel scan") {
                        self.sources[source_number].scan_job.cancel();
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        "",
                        "Stop indexing this source; earlier results remain available.",
                    );
                } else {
                    let refresh = ui.button(if index.products.is_empty() {
                        "Scan products"
                    } else {
                        "Refresh index"
                    });
                    item_tip(
                        ui,
                        tutorial_tips,
                        "",
                        "Scan this source again after files change on disk.",
                    );
                    if refresh {
                        self.refresh(source_number, source);
                    }
                }
                if let Some(error) = &self.sources[source_number].error {
                    ui.text_wrapped(format!("Index: {error}"));
                }
                ui.separator();
                ui.text("FIND PRODUCTS");
                ui.set_next_item_width(-1.0);
                if ui
                    .input_text("##product_name_search", &mut self.search)
                    .hint("Search name or path")
                    .build()
                {
                    self.dirty = true;
                    self.selected_product = None;
                }
                item_tip(
                    ui,
                    tutorial_tips,
                    "",
                    "Filter products by filename or relative path.",
                );
                self.draw_product_filters(ui, fields, tutorial_tips);
                self.rebuild_visible();
                ui.separator();
                ui.text(format!("PRODUCTS ({} matching)", self.filtered.len()));
                let preferred_width = columns.iter().map(|column| product_column_header(*column).1).sum::<f32>()
                    + columns.len() as f32 * TABLE_CELL_PADDING[0] * 2.0;
                let table_width = ui.content_region_avail()[0].min(preferred_width);
                let header_height = ui.frame_height() + 2.0 * TABLE_CELL_PADDING[1];
                let row_height = ui.text_line_height() + 2.0 * TABLE_CELL_PADDING[1];
                // Resized columns can need horizontal scrolling even when defaults fit.
                let horizontal_scrollbar = ui.clone_style().scrollbar_size();
                let content_height = header_height
                    + self.filtered.len() as f32 * row_height
                    + horizontal_scrollbar
                    + 2.0 * TABLE_CELL_PADDING[1];
                let table_height = (ui.content_region_avail()[1] - self.product_footer_height)
                    .max(60.0)
                    .min(content_height);
                if let Some(_table) = ui.begin_table_with_sizing(
                    format!("products##{}_{columns:?}", source.id),
                    columns.len(),
                    TableOptions::new()
                        .flags(
                            TableFlags::ROW_BG
                                | TableFlags::BORDERS_INNER_H
                                | TableFlags::RESIZABLE
                                | TableFlags::SCROLL_X
                                | TableFlags::SCROLL_Y
                                | TableFlags::SORTABLE,
                        )
                        .sizing_policy(TableSizingPolicy::FixedFit),
                    [table_width, table_height],
                    0.0,
                ) {
                    for column in &columns {
                        let (label, width) = product_column_header(*column);
                        let index_only = fields.index && fields.date.is_none() && fields.time.is_none() && !fields.orbit;
                        let default_sort = if index_only { ProductColumn::Index } else { ProductColumn::Name };
                        let flags = if *column == default_sort { TableColumnFlags::DEFAULT_SORT } else { TableColumnFlags::NONE };
                        ui.table_setup_column_fixed_width(label, flags, width);
                    }
                    ui.table_headers_row();
                    if let Some(mut specs) = ui.table_get_sort_specs() {
                        if let Some(spec) = specs.iter().next() {
                            let column = columns[usize::from(spec.column_index)];
                            let descending =
                                spec.sort_direction == dear_app::imgui::SortDirection::Descending;
                            if self.sort_column != column
                                || self.sort_descending != descending
                                || specs.is_dirty()
                            {
                                self.sort_column = column;
                                self.sort_descending = descending;
                                self.dirty = true;
                            }
                        }
                        specs.clear_dirty(ui);
                    }
                    self.rebuild_visible();
                    let mut clipper = ListClipper::new(self.filtered.len()).begin(ui);
                    while clipper.step() {
                        for row in clipper.display_range() {
                            let product_number = self.filtered[row];
                            let index = &mut self.sources[source_number];
                            let product = &index.products[product_number];
                            ui.table_next_row();
                            let hovered =
                                ui.table_get_hovered_row().row() == ui.table_get_row_index();
                            ui.table_next_column();
                            let selected =
                                self.selected_product.as_ref() == Some(&product.relative_path);
                            let row_bg = if selected {
                                mix_color(product_surface, palette.accent, 0.42)
                            } else if hovered {
                                mix_color(product_surface, palette.accent, 0.14)
                            } else {
                                [0.0, 0.0, 0.0, 0.0]
                            };
                            if selected || hovered {
                                ui.table_set_row_bg0_color(row_bg);
                            }
                            let _header = ui.push_style_color(StyleColor::Header, row_bg);
                            let _header_hovered =
                                ui.push_style_color(StyleColor::HeaderHovered, row_bg);
                            let _header_active =
                                ui.push_style_color(StyleColor::HeaderActive, row_bg);
                            let selectable_clicked = ui
                                .selectable_config(format!("{}##product_{row}", product.filename))
                                .selected(selected)
                                .span_all_columns(true)
                                .build();
                            if selectable_clicked
                                || (hovered && ui.is_mouse_clicked(MouseButton::Left))
                            {
                                self.selected_product = Some(product.relative_path.clone());
                            }
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Select a product, then open it as File A or B below.",
                            );
                            for column in columns.iter().skip(1) {
                                ui.table_next_column();
                                match column {
                                    ProductColumn::Path => {
                                        // Canonicalize visible paths once, not on every UI frame.
                                        let label = index.display_paths.entry(product_number).or_insert_with(|| display_path(&source.root.join(&product.relative_path)));
                                        ui.text(label.as_str());
                                    }
                                    ProductColumn::Date => ui.text(product.date_label()),
                                    ProductColumn::Time => ui.text(if product.time.is_empty() { "—" } else { &product.time }),
                                    ProductColumn::Orbit => ui.text(if product.orbit.is_empty() { "—" } else { &product.orbit }),
                                    ProductColumn::Index => ui.text(if product.index.is_empty() { "—" } else { &product.index }),
                                    ProductColumn::Size => ui.text(format!("{:.1} MB", product.size as f64 / 1_000_000.0)),
                                    ProductColumn::Name => unreachable!(),
                                }
                            }
                        }
                    }
                }
                let footer_start = ui.cursor_pos_y();
                ui.separator();
                ui.text("SELECTED PRODUCT");
                let file_b = file_paths[1].or(pending_b);
                let selected_path = self
                    .selected_product
                    .as_ref()
                    .map(|relative| source.root.join(relative));
                for (slot, label, path) in [(0, "A", file_paths[0]), (1, "B", file_b)] {
                    let _disabled = ui.begin_disabled_with_cond(selected_path.is_none());
                    let open_selected = ui.button(format!("Open as {label}"));
                    drop(_disabled);
                    if open_selected {
                        if let Some(path) = selected_path.clone() {
                            open = Some((slot, path));
                        }
                    }
                    item_tip(
                        ui,
                        tutorial_tips,
                        "",
                        if slot == 0 {
                            "Open the selected product in the primary file slot."
                        } else {
                            "Open the selected product for comparison with File A."
                        },
                    );
                    ui.same_line();
                    ui.text_wrapped(file_slot_summary(label, path));
                }
                if let Some(relative) = &self.selected_product {
                    let selected = self.sources[source_number]
                        .products
                        .iter()
                        .find(|product| &product.relative_path == relative);
                    if selected.is_some_and(|product| fields.missing_metadata(product)) {
                        let pending = self.sources[source_number].metadata_job.is_busy();
                        let _disabled = ui.begin_disabled_with_cond(pending);
                        if ui.button("Read product metadata") {
                            self.read_selected_metadata(source_number, source, relative.clone());
                        }
                        drop(_disabled);
                        if !pending {
                            item_tip(
                                ui,
                                tutorial_tips,
                                "",
                                "Read missing enabled date, time, or orbit fields from the product file.",
                            );
                        }
                    }
                }
                self.product_footer_height = (ui.cursor_pos_y() - footer_start).max(1.0);
            });
        drop(_product_spacing);
        drop(_product_padding);
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fields_for_mask(mask: usize) -> ProductFields {
        ProductFields {
            date: (mask & 1 != 0).then_some(DatePrecision::Day),
            time: (mask & 2 != 0).then_some(TimePrecision::Second),
            orbit: mask & 4 != 0,
            index: mask & 8 != 0,
        }
    }

    #[test]
    fn scan_task_label_reports_the_running_product_count() {
        assert_eq!(scan_task_label(0), "index (0 products found)");
        assert_eq!(scan_task_label(1), "index (1 product found)");
        assert_eq!(scan_task_label(42), "index (42 products found)");
    }

    #[test]
    fn product_columns_follow_all_metadata_combinations() {
        for mask in 0..16 {
            let columns = product_columns(fields_for_mask(mask));
            assert_eq!(columns[0], ProductColumn::Name);
            assert_eq!(columns[1], ProductColumn::Path);
            assert_eq!(*columns.last().unwrap(), ProductColumn::Size);
            for (bit, field) in [
                ProductColumn::Date,
                ProductColumn::Time,
                ProductColumn::Orbit,
                ProductColumn::Index,
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(columns.contains(&field), mask & (1 << bit) != 0);
            }
        }
    }

    #[test]
    fn source_switch_ignores_hidden_filters_and_resets_hidden_sort() {
        let settings = Settings::load().unwrap();
        let mut sources = vec![settings.dataset_sources[0].clone(); 2];
        for (number, source) in sources.iter_mut().enumerate() {
            source.id = format!("field_test_{number}");
            source.cache_path = PathBuf::from(format!("/missing-h5jive-field-test-{number}.json"));
        }
        sources[0].path_fields = fields_for_mask(8);
        sources[1].path_fields = fields_for_mask(2);
        let mut browser = DatasetBrowser::new(&sources);
        browser.sources[0].products = vec![Product {
            index: "0002".into(),
            ..Default::default()
        }];
        browser.sources[1].products = vec![Product {
            index: "10".into(),
            time: "08:30:15".into(),
            ..Default::default()
        }];
        browser.date_search = "invalid hidden date".into();
        browser.orbit_search = "hidden orbit".into();
        browser.time_search = "invalid hidden time".into();
        browser.index_search = "2".into();
        browser.sort_column = ProductColumn::Time;
        browser.rebuild_visible();
        assert_eq!(browser.filtered, [0]);
        assert_eq!(browser.sort_column, ProductColumn::Name);

        browser.selected_source = 1;
        browser.time_search = "08:30".into();
        browser.sort_column = ProductColumn::Index;
        browser.dirty = true;
        browser.rebuild_visible();
        assert_eq!(browser.filtered, [0]);
        assert_eq!(browser.sort_column, ProductColumn::Name);
    }

    #[test]
    fn browser_renders_every_metadata_layout_and_source_switch() {
        use dear_app::imgui::{Condition, Context};
        let settings = Settings::load().unwrap();
        let sources: Vec<_> = (0..16)
            .map(|mask| {
                let mut source = settings.dataset_sources[0].clone();
                source.id = format!("layout_{mask}");
                source.cache_path = PathBuf::from(format!("/missing-h5jive-layout-{mask}.json"));
                source.path_fields = fields_for_mask(mask);
                source
            })
            .collect();
        let mut browser = DatasetBrowser::new(&sources);
        for source in &mut browser.sources {
            source.products = vec![Product {
                filename: "one.nc".into(),
                relative_path: "one.nc".into(),
                year: "2026".into(),
                time: "08:30:15".into(),
                orbit: "42".into(),
                index: "9".into(),
                ..Default::default()
            }];
        }
        browser.sources[8].products = ["10", "2", "9"]
            .into_iter()
            .map(|value| Product {
                filename: format!("frame_{value}.nc"),
                relative_path: format!("frame_{value}.nc"),
                index: value.into(),
                ..Default::default()
            })
            .collect();
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1440.0, 900.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        for source in 0..sources.len() {
            browser.selected_source = source;
            browser.dirty = true;
            let ui = context.frame();
            ui.window("Metadata layouts")
                .size([1400.0, 850.0], Condition::Always)
                .build(|| {
                    browser.draw(ui, &sources, [None, None], None, &settings, 780.0);
                });
            if source == 8 {
                assert_eq!(browser.sort_column, ProductColumn::Index);
                let values: Vec<_> = browser
                    .filtered
                    .iter()
                    .map(|&n| browser.sources[8].products[n].index.as_str())
                    .collect();
                assert_eq!(values, ["2", "9", "10"]);
            } else {
                assert_eq!(browser.filtered.len(), 1);
            }
            context.end_frame();
        }
    }

    #[test]
    fn browser_divider_drags_and_keeps_both_panels_visible_after_window_resize() {
        use dear_app::imgui::{Condition, Context, MouseButton};
        let settings = Settings::load().unwrap();
        let mut source = settings.dataset_sources[0].clone();
        source.cache_path = PathBuf::from("/missing-browser-divider-test.json");
        let sources = vec![source];
        let mut browser = DatasetBrowser::new(&sources);
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let draw = |context: &mut Context, browser: &mut DatasetBrowser, width: f32| {
            let ui = context.frame();
            let mut top = [0.0, 0.0];
            let mut available = 0.0;
            ui.window("Browser divider test")
                .position([0.0, 0.0], Condition::Always)
                .size([width, 700.0], Condition::Always)
                .build(|| {
                    top = ui.cursor_screen_pos();
                    available = ui.content_region_avail()[0];
                    browser.draw(ui, &sources, [None, None], None, &settings, 640.0);
                });
            context.end_frame();
            (top, available)
        };
        draw(&mut context, &mut browser, 1000.0);
        let (top, _) = draw(&mut context, &mut browser, 1000.0);
        let initial = browser.source_panel_width.unwrap();
        let cursor = [
            top[0] + initial + settings.splitter_width * 0.5,
            top[1] + 100.0,
        ];
        context.io_mut().add_mouse_pos_event(cursor);
        draw(&mut context, &mut browser, 1000.0);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, true);
        draw(&mut context, &mut browser, 1000.0);
        context
            .io_mut()
            .add_mouse_pos_event([cursor[0] + 100.0, cursor[1]]);
        draw(&mut context, &mut browser, 1000.0);
        context
            .io_mut()
            .add_mouse_button_event(MouseButton::Left, false);
        draw(&mut context, &mut browser, 1000.0);
        assert!((browser.source_panel_width.unwrap() - initial - 100.0).abs() < 1.0);

        let (_, available) = draw(&mut context, &mut browser, 400.0);
        let width = browser.source_panel_width.unwrap();
        let usable = available - settings.splitter_width;
        assert!(width >= settings.sidebar_min_width.min(usable * 0.5));
        assert!(usable - width >= settings.viewer_min_width.min(usable * 0.5));
    }

    #[test]
    fn file_slot_summary_uses_path_or_assign_hint() {
        let path = Path::new("/data/file_a.nc");
        assert_eq!(
            file_slot_summary("A", Some(path)),
            format!("File A: {}", display_path(path))
        );
        assert_eq!(
            file_slot_summary("B", None),
            "File B: Select a product to assign it to file A or B."
        );
    }

    #[test]
    fn source_facts_summarize_level_platform_sensor_and_tags() {
        let source = DatasetSource {
            id: "gome2".into(),
            name: "GOME-2 L1B".into(),
            root: PathBuf::from("/data/gome2"),
            format: "GOME-2 Level 1B".into(),
            platform: "MetOp M0?".into(),
            sensor: "GOME-2".into(),
            product_type: "GO2_L1B___".into(),
            version: "3.1".into(),
            tags: vec!["gome2".into(), "metop".into(), "uvn".into(), "l1b".into()],
            product_regex: "[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: PathBuf::from("/tmp/gome2.json"),
            overpass: OverpassDiscovery::default(),
        };
        assert_eq!(
            source_facts(&source),
            [
                "Level 1B",
                "MetOp",
                "GOME-2",
                "GO2 L1B",
                "Version 3.1",
                "#uvn"
            ]
        );

        let source = DatasetSource {
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            name: "Sentinel-5P TROPOMI L1B".into(),
            format: "Sentinel-5P TROPOMI".into(),
            tags: vec![
                "s5p".into(),
                "sentinel-5p".into(),
                "tropomi".into(),
                "radiance".into(),
                "l1b".into(),
            ],
            ..source
        };
        assert_eq!(source_facts(&source), ["Level 1B", "#s5p", "#radiance"]);
    }

    #[test]
    fn registered_example_repositories_are_indexed() {
        let settings = Settings::load().unwrap();
        let gome = settings
            .dataset_sources
            .iter()
            .find(|source| source.id == "gome")
            .unwrap();
        assert_eq!(gome.format, "GOME Level 1B");
        assert_eq!(gome.platform, "ERS-2");
        assert_eq!(gome.sensor, "GOME");
        assert_eq!(gome.product_type, "GOM_L1B___");
        assert!(source_matches_tags(gome, Some("gome"), "uvn"));
        assert!(!source_matches_tags(gome, Some("s5p"), ""));
        assert!(settings
            .dataset_sources
            .iter()
            .all(|source| source.id != "fdr_l1a" && source.id != "fdr_l1b"));
        assert!(settings
            .dataset_rules
            .iter()
            .any(|rule| rule.file_glob == "ESA_FDR_ATMOS__L1?_UVN__*.nc"));
        for source in &settings.dataset_sources {
            if !source.root.is_dir() {
                continue;
            }
            let products = scan_source(source, &|| false, &|_| {}).unwrap();
            if products.is_empty() {
                continue;
            }
            let expected = match source.id.as_str() {
                "s5p" => 3,
                "era5_example" => 1,
                _ => 5,
            };
            assert_eq!(products.len(), expected, "{}", source.id);
            assert!(products.iter().all(|product| {
                product.year.len() == 4
                    && product.month.len() == 2
                    && (product.day.len() == 2 || source.id == "era5_example")
            }));
            if source.id == "gome" {
                assert_eq!(products[0].orbit, "73861");
            }
            if source.id == "gome2" {
                assert_eq!(products[0].orbit, "32260");
            }
        }
    }

    #[test]
    fn large_index_filters_and_sorts_without_rendering_all_rows() {
        let mut browser = DatasetBrowser::new(&[]);
        browser.sources.push(SourceIndex {
            display_paths: HashMap::new(),
            fields: ProductFields {
                date: Some(DatePrecision::Day),
                time: None,
                orbit: true,
                index: false,
            },
            products: (0..70_001)
                .rev()
                .map(|number| Product {
                    filename: format!("{number:05}_gome.nc"),
                    relative_path: format!("2013/01/12/{number:05}_gome.nc"),
                    year: "2013".into(),
                    month: "01".into(),
                    day: "12".into(),
                    orbit: format!("{number:05}"),
                    index: String::new(),
                    time: String::new(),
                    size: number,
                })
                .collect(),
            error: None,
            scan_progress: ScanProgress::default(),
            scan_job: ProgressJob::default(),
            cache_write_job: BackgroundJob::default(),
            cache_dirty: false,
            available: None,
            availability_job: BackgroundJob::default(),
            last_availability_check: None,
            metadata_job: BackgroundJob::default(),
        });
        browser.rebuild_visible();
        assert_eq!(browser.filtered.len(), 70_001);
        assert_eq!(browser.filtered[0], 70_000);
        browser.search = "69999".into();
        browser.dirty = true;
        browser.rebuild_visible();
        assert_eq!(browser.filtered.len(), 1);
        browser.search.clear();
        browser.date_search = "2013-01-12".into();
        browser.orbit_search = "69999".into();
        browser.dirty = true;
        browser.rebuild_visible();
        assert_eq!(browser.filtered.len(), 1);
        browser.date_search = "****/01/**-****/02/**".into();
        browser.orbit_search = "69999-70000".into();
        browser.dirty = true;
        browser.rebuild_visible();
        assert_eq!(browser.filtered.len(), 2);
        browser.orbit_search = "69999".into();
        browser.date_search = "2013/01/13".into();
        browser.dirty = true;
        browser.rebuild_visible();
        assert!(browser.filtered.is_empty());
        browser.date_search = "not a date".into();
        browser.dirty = true;
        browser.rebuild_visible();
        assert!(browser.filtered.is_empty());
    }

    #[test]
    #[ignore = "manual performance measurement"]
    fn benchmark_seventy_thousand_product_filter() {
        let mut browser = DatasetBrowser::new(&[]);
        browser.sources.push(SourceIndex {
            display_paths: HashMap::new(),
            fields: ProductFields {
                date: Some(DatePrecision::Day),
                time: None,
                orbit: true,
                index: false,
            },
            products: (0..70_000)
                .map(|number| Product {
                    filename: format!("{number:05}_gome.nc"),
                    relative_path: format!("2013/01/12/{number:05}_gome.nc"),
                    year: "2013".into(),
                    month: "01".into(),
                    day: "12".into(),
                    orbit: format!("{number:05}"),
                    index: String::new(),
                    time: String::new(),
                    size: number,
                })
                .collect(),
            error: None,
            scan_progress: ScanProgress::default(),
            scan_job: ProgressJob::default(),
            cache_write_job: BackgroundJob::default(),
            cache_dirty: false,
            available: None,
            availability_job: BackgroundJob::default(),
            last_availability_check: None,
            metadata_job: BackgroundJob::default(),
        });
        for (label, name, date, orbit) in [
            ("all", "", "", ""),
            ("name and date", "gome", "2013-01-12", ""),
            ("orbit", "", "", "69999"),
        ] {
            browser.search = name.into();
            browser.date_search = date.into();
            browser.orbit_search = orbit.into();
            let start = std::time::Instant::now();
            for _ in 0..20 {
                browser.dirty = true;
                browser.rebuild_visible();
                std::hint::black_box(browser.filtered.len());
            }
            eprintln!(
                "filter {label}: {:.2} ms/iteration",
                start.elapsed().as_secs_f64() * 50.0
            );
        }
    }

    #[test]
    fn browser_table_renders_with_a_registered_source() {
        use dear_app::imgui::{Condition, Context};
        let mut context = Context::create();
        context.set_ini_filename(None::<String>).unwrap();
        context.io_mut().set_display_size([1200.0, 800.0]);
        context.io_mut().set_delta_time(1.0 / 60.0);
        context
            .font_atlas()
            .try_claim_legacy_renderer()
            .unwrap()
            .build();
        let sources = vec![DatasetSource {
            id: "test".into(),
            name: "Test dataset".into(),
            root: PathBuf::from("/missing-dataset-browser-test"),
            format: "gome_l1b".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec!["test".into()],
            product_regex: "[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: PathBuf::from("/missing-cache-test.json"),
            overpass: OverpassDiscovery::default(),
        }];
        let mut browser = DatasetBrowser::new(&sources);
        let settings = Settings::load().unwrap();
        let ui = context.frame();
        ui.window("Dataset browser smoke")
            .size([1100.0, 700.0], Condition::Always)
            .build(|| {
                browser.draw(ui, &sources, [None, None], None, &settings, 640.0);
            });
    }

    #[test]
    fn cached_products_survive_a_missing_mount() {
        let base =
            std::env::temp_dir().join(format!("h5jive_dataset_mount_test_{}", std::process::id()));
        let root = base.join("mounted");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("2020_42.nc"), b"mock").unwrap();
        let source = DatasetSource {
            id: "mount_test".into(),
            name: "Mount test".into(),
            root: root.clone(),
            format: "gome_l1b".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec!["test".into()],
            product_regex: "^(?P<year>[0-9]{4})_(?P<orbit>[0-9]+)[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: base.join("index.json"),
            overpass: OverpassDiscovery::default(),
        };
        let products = scan_source(&source, &|| false, &|_| {}).unwrap();
        write_cache(&source, &products).unwrap();
        fs::remove_dir_all(root).unwrap();
        let browser = DatasetBrowser::new(&[source]);
        assert_eq!(browser.sources[0].products.len(), 1);
        assert!(!browser.sources[0].scan_job.is_busy());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn uncached_registration_waits_for_explicit_scan() {
        let base = std::env::temp_dir().join(format!(
            "h5jive_dataset_initial_scan_{}",
            std::process::id()
        ));
        let root = base.join("repository");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("product.nc"), b"mock").unwrap();
        let source = DatasetSource {
            id: "initial_scan_test".into(),
            name: "Initial scan".into(),
            root,
            format: "gome_l1b".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec!["test".into()],
            product_regex: "[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: base.join("index.json"),
            overpass: OverpassDiscovery::default(),
        };
        let mut browser = DatasetBrowser::new(&[source.clone()]);
        browser.poll(&[source.clone()], &mut NoticeCenter::default());
        assert!(!browser.sources[0].scan_job.is_busy());
        assert!(browser.sources[0].products.is_empty());
        assert!(!source.cache_path.exists());
        browser.refresh(0, &source);
        for _ in 0..100 {
            browser.poll(&[source.clone()], &mut NoticeCenter::default());
            if !browser.sources[0].scan_job.is_busy()
                && !browser.sources[0].cache_write_job.is_busy()
                && source.cache_path.exists()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(browser.sources[0].products.len(), 1);
        assert!(source.cache_path.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cache_write_failure_is_reported() {
        let base =
            std::env::temp_dir().join(format!("h5jive_cache_failure_test_{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("blocked"), b"file").unwrap();
        let source = DatasetSource {
            id: "cache_failure_test".into(),
            name: "Cache failure test".into(),
            root: base.clone(),
            format: "gome_l1b".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec![],
            product_regex: "[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: base.join("blocked/index.json"),
            overpass: OverpassDiscovery::default(),
        };
        let mut browser = DatasetBrowser::new(&[source.clone()]);
        browser.sources[0].cache_dirty = true;
        let mut notices = NoticeCenter::default();
        for _ in 0..100 {
            browser.poll(&[source.clone()], &mut notices);
            if notices.iter().any(|notice| {
                notice.kind == NoticeKind::Error
                    && notice
                        .message
                        .contains("Could not save dataset index cache")
            }) {
                fs::remove_dir_all(base).unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        fs::remove_dir_all(base).unwrap();
        panic!("cache write failure did not reach the notice stack");
    }

    #[test]
    fn newer_cache_snapshot_is_saved_after_an_inflight_write() {
        let base =
            std::env::temp_dir().join(format!("h5jive_cache_update_test_{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let source = DatasetSource {
            id: "cache_update_test".into(),
            name: "Cache update test".into(),
            root: base.clone(),
            format: "gome_l1b".into(),
            platform: String::new(),
            sensor: String::new(),
            product_type: String::new(),
            version: String::new(),
            tags: vec![],
            product_regex: "[.]nc$".into(),
            path_fields: ProductFields::default(),
            cache_path: base.join("index.json"),
            overpass: OverpassDiscovery::default(),
        };
        let mut browser = DatasetBrowser::new(&[source.clone()]);
        browser.sources[0].cache_dirty = true;
        browser.poll(&[source.clone()], &mut NoticeCenter::default());
        browser.sources[0].products.push(Product {
            filename: "new.nc".into(),
            relative_path: "new.nc".into(),
            year: "2026".into(),
            month: "11".into(),
            day: "28".into(),
            orbit: "1".into(),
            index: String::new(),
            time: String::new(),
            size: 1,
        });
        browser.sources[0].cache_dirty = true;
        for _ in 0..100 {
            browser.poll(&[source.clone()], &mut NoticeCenter::default());
            if !browser.sources[0].cache_dirty && !browser.sources[0].cache_write_job.is_busy() {
                assert_eq!(read_cache(&source).unwrap().len(), 1);
                fs::remove_dir_all(base).unwrap();
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        fs::remove_dir_all(base).unwrap();
        panic!("newer cache snapshot was not saved");
    }

    #[test]
    fn product_metadata_can_fill_missing_date_and_orbit() {
        let settings = Settings::load().unwrap();
        let Some(source) = settings
            .dataset_sources
            .iter()
            .find(|source| source.id == "gome2")
        else {
            return;
        };
        let path = source.root.join("01/12/20130112080756Z_32344_gome.nc");
        if !path.exists() {
            return;
        }
        assert_eq!(
            read_product_metadata(&path).unwrap()[..4],
            ["2013", "01", "12", "32344"]
        );
    }
}
