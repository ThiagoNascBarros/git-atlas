//! Icons, fonts and images embedded in the executable.

use std::borrow::Cow;

use gitatlas_core::accounts::Site;
use gpui_kit::{App, AssetSource, Result, SharedString, component::IconNamed};

/// The brand's symbol, a path for [`gpui_kit::img`].
pub const SYMBOL: &str = "brand/icon.png";

const GITHUB: &str = "icons/logo-github.svg";
const GITLAB: &str = "icons/logo-gitlab.svg";
const BITBUCKET: &str = "icons/logo-bitbucket.svg";

/// The brand of a site, from Simple Icons, in the color of the surrounding text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Logo(Site);

impl Logo {
    pub fn of(site: Site) -> Self {
        Self(site)
    }
}

impl IconNamed for Logo {
    fn path(self) -> SharedString {
        match self.0 {
            Site::GitHub => GITHUB,
            Site::GitLab => GITLAB,
            Site::Bitbucket => BITBUCKET,
        }
        .into()
    }
}

macro_rules! app_icons {
    ($($(#[$about:meta])* $name:ident => $file:literal,)*) => {
        /// GitAtlas's Fluent icons. The color comes from the surrounding text.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum AppIcon { $($(#[$about])* $name,)* }

        impl IconNamed for AppIcon {
            fn path(self) -> SharedString {
                match self { $(Self::$name => concat!("icons/fluent-", $file, ".svg").into(),)* }
            }
        }

        const FILES: &[(&str, &[u8])] = &[
            (SYMBOL, include_bytes!("../assets/icon.png")),
            (GITHUB, include_bytes!("../assets/icons/logo-github.svg")),
            (GITLAB, include_bytes!("../assets/icons/logo-gitlab.svg")),
            (BITBUCKET, include_bytes!("../assets/icons/logo-bitbucket.svg")),
            $((
                concat!("icons/fluent-", $file, ".svg"),
                include_bytes!(concat!("../assets/icons/fluent-", $file, ".svg")),
            ),)*
        ];
    };
}

app_icons! {
    Add => "add",
    Archive => "archive",
    ArchiveBack => "archive-arrow-back",
    ArrowDown => "arrow-down",
    ArrowLeft => "arrow-left",
    ArrowNext => "arrow-next",
    ArrowRight => "arrow-right",
    ArrowSwap => "arrow-swap",
    ArrowSync => "arrow-sync",
    ArrowUp => "arrow-up",
    ArrowUpDown => "arrow-bidirectional-up-down",
    Beaker => "beaker",
    Box => "box",
    Branch => "branch",
    Bug => "bug",
    Checkmark => "checkmark-circle",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    CloudArrowDown => "cloud-arrow-down",
    /// The two parts of the one before, for when only the arrow moves.
    CloudArrowDownBack => "cloud-arrow-down-back",
    CloudArrowDownFront => "cloud-arrow-down-front",
    Compare => "branch-compare",
    Copy => "copy",
    Cube => "cube",
    Delete => "delete",
    Desktop => "desktop",
    Dismiss => "dismiss",
    Document => "document",
    DocumentSettings => "document-settings",
    DocumentText => "document-text",
    Edit => "edit",
    Error => "error-circle",
    Eye => "eye",
    Filter => "filter",
    Flow => "branch-fork",
    Folder => "folder",
    FolderOpen => "folder-open",
    Globe => "globe",
    GlobeForward => "globe-arrow-forward",
    History => "history",
    Info => "info",
    Lightbulb => "lightbulb",
    Link => "link",
    List => "text-bullet-list",
    Paste => "clipboard-paste",
    Pause => "pause",
    Merge => "merge",
    Moon => "weather-moon",
    Person => "person",
    PersonKey => "person-key",
    Pin => "pin",
    PinOff => "pin-off",
    PlugDisconnected => "plug-disconnected",
    Redo => "arrow-redo",
    Rename => "rename",
    Save => "save",
    Search => "search",
    Settings => "settings",
    ShieldQuestion => "shield-question",
    SplitHorizontal => "split-horizontal",
    SplitVertical => "split-vertical",
    Subtract => "subtract",
    SubtractMultiple => "subtract-square-multiple",
    Sun => "weather-sunny",
    Swap => "arrow-swap",
    Tag => "tag",
    Undo => "arrow-undo",
    Warning => "warning",
    Whitespace => "text-paragraph",
    WindowNew => "window-new",
    Wrench => "wrench",
}

/// GitAtlas's files and, where they are missing, the ones the kit's components use.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match FILES.iter().find(|(name, _)| *name == path) {
            Some((_, bytes)) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = gpui_kit::assets::Assets.list(path)?;
        names.extend(
            FILES.iter().filter(|(name, _)| name.starts_with(path)).map(|(name, _)| (*name).into()),
        );
        Ok(names)
    }
}

pub fn load_fonts(cx: &App) -> Result<()> {
    cx.text_system().add_fonts(vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/CascadiaCode-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/CascadiaCode-Bold.ttf")),
    ])
}
