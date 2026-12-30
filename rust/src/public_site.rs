//! Public-site branding snapshot.
//!
//! The deployment profile decides whether a public site exists at all; this
//! module owns the *content* of that site and nothing else. It resolves
//! operator configuration plus at most two operator images into one immutable
//! snapshot that a published generation carries, so a request never reads
//! configuration and never touches the filesystem.
//!
//! Two rules decide what happens when an operator asset is unusable, and they
//! must not be blurred:
//!
//! * An inability to honour an operator *declaration* — an asset directory
//!   that is missing, is not a directory, or cannot be listed — fails the
//!   generation build. The operator asked for something the instance cannot
//!   provide.
//! * A malformed *optional value inside it* — a file that is too large, has a
//!   refused name or extension, or cannot be read — degrades that one slot to
//!   the embedded default and records one secret-free diagnostic.
//!
//! The second rule is not a "starts degraded" violation: a logo is not a
//! prerequisite, the fallback is a complete and correct rendering, and it can
//! neither grant access nor weaken a control.

use std::{path::Path, sync::Arc};

use sha2::{Digest, Sha256};

use crate::{config::Config, deployment::DeploymentProfile};

/// Longest operator-supplied file name echoed in a diagnostic.
const MAX_DIAGNOSTIC_VALUE_BYTES: usize = 64;

/// Largest operator asset accepted, in bytes.
const ASSET_MAX_BYTES: u64 = 512 * 1024;

/// The slots an operator may fill.
const ASSET_SLOTS: [&str; 2] = ["logo", "favicon"];

/// The allowlisted media types, keyed by file extension.
const ASSET_MEDIA_TYPES: [(&str, &str); 6] = [
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("ico", "image/x-icon"),
];

/// Embedded default brand name.
const DEFAULT_BRAND_NAME: &str = "EggPool";
/// Embedded default tagline.
const DEFAULT_TAGLINE: &str = "One gateway, many upstreams.";
/// Embedded default landing paragraph.
const DEFAULT_INTRO: &str = "A single endpoint in front of several upstream providers, with per-account routing, \
     quota windows, and an audited usage history.";
/// Embedded default pricing body.
const DEFAULT_PRICING_COPY: &str = "This deployment does not publish plan prices. Ask the operator for the plans and terms \
     that apply to you.";
/// The embedded stylesheet.
///
/// It is a Rust constant rather than a file under the runtime asset tree so
/// the public surface introduces no second asset-manifest scheme.
pub(crate) const PUBLIC_PRESENTATION_REVISION: &str = "13f69aa6bdc22010";

pub const SITE_CSS: &str = r#":root{
--site-page:#101213;
--site-surface:#212427;
--site-surface-2:#2d3033;
--site-text:#e9ebed;
--site-muted:#9ca3ab;
--site-border:#2c3035;
--site-border-strong:#5e6973;
--site-primary:#eef0f2;
--site-primary-text:#000000;
--site-accent:#f39f3f;
--site-accent-text:#000000;
--site-shadow:0 18px 44px -28px #070808;
--site-raise:0 1px 2px #070808,0 12px 28px -14px #070808;
--site-radius-sm:6px;
--site-radius:10px;
--site-radius-lg:18px;
--site-step:3px;
--site-max:72rem;
--site-measure:68ch;
--site-rhythm:clamp(2.75rem,6vw,4.5rem);
--site-font:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;
--site-mono:ui-monospace,SFMono-Regular,"SF Mono",Menlo,Consolas,"Liberation Mono",monospace;
--chart-1:#3b82f6;
--chart-2:#8b5cf6;
--chart-3:#10b981;
--chart-4:#f59e0b;
--chart-5:#ef4444;
--chart-6:#94a3b8;
}
*,*::before,*::after{box-sizing:border-box}
html{-webkit-text-size-adjust:100%;min-width:0}
body{margin:0;font-family:var(--site-font);font-size:17px;line-height:1.65;color:var(--site-text);
background-color:var(--site-page);overflow-wrap:anywhere;-webkit-font-smoothing:antialiased}
a{color:var(--site-accent);text-underline-offset:.18em}
a:hover{color:var(--site-text)}
h1,h2,h3{font-family:var(--site-font);font-weight:700;line-height:1.2;letter-spacing:-.018em;margin:0 0 .5rem}
p{margin:0 0 .9rem}
p:last-child{margin-bottom:0}
:focus-visible{outline:2px solid var(--site-accent);outline-offset:3px;border-radius:2px}
.site-skip{position:absolute;top:-3.5rem;left:1rem;z-index:5;padding:.55rem .9rem;background:var(--site-surface);
color:var(--site-text);border:1px solid var(--site-border-strong);border-radius:var(--site-radius-sm);
font-size:.84rem;text-decoration:none}
.site-skip:focus{top:.75rem}
.site-shell{width:100%;max-width:var(--site-max);margin:0 auto;padding:0 clamp(1rem,4vw,1.5rem)}
.site-header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:1rem;
padding-block:clamp(1.1rem,3vw,1.6rem);min-width:0}
.site-identity{display:flex;align-items:center;gap:.7rem;min-width:0}
.site-logo{width:2.25rem;height:2.25rem;flex:0 0 auto;border-radius:var(--site-radius-sm);
border:1px solid var(--site-border);background:var(--site-surface);object-fit:contain}
.site-brand-text{display:flex;flex-direction:column;min-width:0}
.site-brand{font-size:1.05rem;font-weight:700;margin:0;color:var(--site-text);text-decoration:none;letter-spacing:-.012em}
.site-brand-text>.site-sprite{color:var(--site-accent)}
.site-tagline{margin:.05rem 0 0;color:var(--site-muted);font-size:.82rem}
.site-main{display:block;min-width:0}
.site-nav{display:flex;align-items:center;gap:.15rem;min-width:0;margin:0 0 2.5rem;padding:0 0 .35rem;
border-bottom:1px solid var(--site-border);overflow-x:auto;scrollbar-width:thin;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
.site-nav a{display:inline-flex;align-items:center;flex:0 0 auto;min-height:44px;padding:0 .7rem;
color:var(--site-muted);font-size:.9rem;font-weight:500;text-decoration:none;white-space:nowrap;
border-radius:var(--site-radius-sm)}
.site-nav a:hover{color:var(--site-text);background:var(--site-surface)}
.site-nav a[aria-current=page]{color:var(--site-text);font-weight:600;box-shadow:inset 0 -2px 0 var(--site-accent)}
.site-nav.site-back{margin-bottom:1rem}
/* The member shell stacks the member's destinations beneath the public
   navigation, and the two rows read as one block: the public row keeps no
   rule of its own, the member row carries the one rule that separates the
   navigation from the page, and a hairline marks where the public row ends
   and the member's own destinations begin. */
.site-public-nav{margin-bottom:0;border-bottom:0}
.site-member-nav{padding-top:.5rem}
.site-member-nav a:first-child{border-left:1px solid var(--site-border);padding-left:.9rem;margin-left:.25rem}
.site-member-name{display:inline-flex;align-items:center;min-height:44px;color:var(--site-muted);font-size:.9rem}
.site-member-form{display:inline-flex;margin:0}
.site-legal-link{color:var(--site-accent);font-weight:600}
.site-band{background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius-lg);
padding:clamp(1.5rem,4vw,2.75rem);margin:0 0 var(--site-rhythm)}
.site-band-head{margin:0 0 1.25rem}
.site-band-head h2{margin:0 0 .4rem;font-size:clamp(1.3rem,2.6vw,1.75rem);letter-spacing:-.022em}
.site-band-head p{margin:0;max-width:var(--site-measure);color:var(--site-muted);font-size:.98rem}
.site-section{margin:0 0 var(--site-rhythm)}
.site-sections{display:block}
.site-sections>.site-card{background:transparent;border:0;border-radius:0;padding:0;margin:0;
padding-top:2.1rem;margin-top:2.1rem;border-top:1px solid var(--site-border)}
.site-sections>.site-card:first-child{border-top:0;padding-top:0;margin-top:0}
.site-section-head{display:flex;flex-wrap:wrap;align-items:baseline;gap:.3rem .95rem;margin:0 0 1.2rem;
padding-bottom:.72rem;border-bottom:1px dotted var(--site-border-strong)}
.site-section-head h2{margin:0;font-size:clamp(1.2rem,2.4vw,1.6rem);letter-spacing:-.022em}
.site-section-head p{margin:0;flex:1 1 20rem;min-width:0;max-width:var(--site-measure);
color:var(--site-muted);font-size:.96rem}
.site-hero{margin:0 0 var(--site-rhythm);padding:clamp(1.75rem,5vw,3.5rem);background:var(--site-surface);
border:1px solid var(--site-border);border-radius:var(--site-radius-lg);box-shadow:var(--site-raise)}
.site-hero-landing{background:linear-gradient(180deg,var(--site-surface),var(--site-surface-2))}
.site-hero-grid{display:grid;grid-template-columns:minmax(0,1.05fr) minmax(0,.95fr);gap:clamp(1.5rem,4vw,3rem);align-items:center}
.site-hero-lead{min-width:0}
.site-eyebrow{display:inline-flex;align-items:center;gap:.5rem;margin:0 0 1rem;color:var(--site-accent);
font-family:var(--site-mono);font-size:.72rem;font-weight:700;letter-spacing:.13em;text-transform:uppercase}
.site-pip{width:.45rem;height:.45rem;border-radius:999px;background:var(--site-accent);flex:0 0 auto}
.site-display{margin:0 0 .8rem;font-size:clamp(2.3rem,5.4vw,3.9rem);line-height:1.04;letter-spacing:-.032em;
font-weight:700;text-wrap:balance}
.site-page-head{margin:0 0 var(--site-rhythm);min-width:0}
.site-page-head h1{margin:0 0 .45rem}
.site-page-head .site-subtitle{margin:0;max-width:var(--site-measure);font-size:1.06rem}
.site-page-lead{margin:0 0 var(--site-rhythm);min-width:0}
.site-page-lead>p{max-width:var(--site-measure)}
.site-crumbs{display:flex;flex-wrap:wrap;align-items:center;gap:.45rem;margin:0 0 .9rem;color:var(--site-muted);
font-family:var(--site-mono);font-size:.68rem;font-weight:700;letter-spacing:.12em;text-transform:uppercase}
.site-crumbs a{display:inline-flex;align-items:center;min-height:44px;color:var(--site-muted);text-decoration:none}
.site-crumbs a:hover{color:var(--site-accent)}
.site-crumb-current{color:var(--site-text)}
.site-hero-subtitle{margin:0 0 .9rem;font-size:clamp(1.05rem,2vw,1.2rem);font-weight:600;letter-spacing:-.012em}
.site-hero-copy{margin:0;max-width:var(--site-measure);color:var(--site-muted);font-size:1.04rem}
.site-hero-copy p{margin:0 0 .7rem}
.site-hero-copy p:last-child{margin-bottom:0}
.site-intro{font-size:1.04rem}
.site-terminal{position:relative;min-width:0;background:var(--site-surface-2);border:1px solid var(--site-border);
border-radius:var(--site-radius);overflow:hidden}
.site-terminal-bar{display:flex;align-items:center;gap:.55rem;padding:.6rem .9rem;background:var(--site-surface);
color:var(--site-muted);border-bottom:1px solid var(--site-border);font-family:var(--site-mono);font-size:.74rem}
.site-terminal-method{color:var(--site-accent);font-weight:700;letter-spacing:.06em}
.site-terminal-title{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.site-terminal-tag{margin-left:auto;color:var(--site-muted);font-size:.64rem;letter-spacing:.13em;text-transform:uppercase}
.site-terminal-block{padding:.95rem 1.05rem;border-bottom:1px solid var(--site-border)}
.site-terminal-block:last-child{border-bottom:0}
.site-terminal-label{display:block;margin:0 0 .45rem;color:var(--site-muted);
font-family:var(--site-mono);font-size:.66rem;letter-spacing:.14em;text-transform:uppercase}
.site-terminal-body{margin:0;font-family:var(--site-mono);font-size:.82rem;line-height:1.6;color:var(--site-text);
white-space:pre-wrap;overflow-wrap:anywhere}
.site-terminal-body code{font:inherit}
.site-terminal-key{color:var(--site-accent);font-weight:700}
.site-terminal-response{color:var(--site-muted)}
.site-terminal-caret{display:inline-block;width:.42rem;height:.95rem;border-radius:1px;background:var(--site-accent);
vertical-align:-.16rem;margin-left:.12rem}
.site-spec{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,13rem),1fr));margin:0;
border:1px solid var(--site-border);border-radius:var(--site-radius);overflow:hidden;background:var(--site-surface-2)}
.site-spec-item{padding:.95rem 1.15rem;border-left:1px solid var(--site-border);min-width:0}
.site-spec-item:first-child{border-left:0}
.site-spec-term{display:block;color:var(--site-muted);font-family:var(--site-mono);font-size:.68rem;
letter-spacing:.13em;text-transform:uppercase}
.site-spec-value{display:block;margin-top:.35rem;font-family:var(--site-mono);font-size:.88rem;overflow-wrap:anywhere}
.site-capabilities{display:flex;flex-wrap:wrap;gap:.5rem .6rem;margin:0 0 var(--site-rhythm);padding:0;list-style:none}
.site-capabilities li{display:inline-flex;align-items:center;gap:.5rem;padding:.38rem .75rem;
border:1px solid var(--site-border);border-radius:999px;background:var(--site-surface);color:var(--site-muted);
font-family:var(--site-mono);font-size:.73rem;letter-spacing:.04em}
.site-capabilities li::before{content:"";width:.35rem;height:.35rem;border-radius:999px;background:var(--site-accent);flex:0 0 auto}
.site-pipeline{display:grid;grid-template-columns:minmax(0,1fr) auto minmax(0,1fr) auto minmax(0,1fr);
gap:.75rem;align-items:stretch;margin:0 0 var(--site-rhythm)}
.site-pipeline-node{min-width:0;padding:1.2rem 1.25rem;background:var(--site-surface);border:1px solid var(--site-border);
border-radius:var(--site-radius)}
.site-pipeline-index{display:block;font-family:var(--site-mono);font-size:.68rem;font-weight:700;
letter-spacing:.16em;color:var(--site-accent)}
.site-pipeline-node h3{margin:.45rem 0 .4rem;font-size:1rem;letter-spacing:-.012em}
.site-pipeline-node p{margin:0;color:var(--site-muted);font-size:.92rem}
.site-pipeline-arrow{display:flex;align-items:center;justify-content:center;color:var(--site-border-strong)}
.site-chevron{display:block;width:18px;height:18px;flex:0 0 auto}
.site-sprite{display:inline-block;width:24px;height:24px;vertical-align:-6px;fill:currentColor}
.site-summary{margin:.25rem 0 0;max-width:var(--site-measure);font-size:1.04rem}
.site-freshness{margin:.6rem 0 1.4rem;color:var(--site-muted);font-size:.87rem}
.site-cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,16rem),1fr));gap:.85rem;margin:0 0 var(--site-rhythm)}
.site-card-link{display:block;padding:1.15rem 1.25rem;background:var(--site-surface);border:1px solid var(--site-border);
border-radius:var(--site-radius);text-decoration:none;color:inherit;overflow-wrap:anywhere;
}
.site-card-link:hover{border-color:var(--site-border-strong);background:var(--site-surface-2)}
.site-card-link h3{display:flex;align-items:baseline;justify-content:space-between;gap:.5rem;margin:0 0 .4rem;font-size:1rem;
letter-spacing:-.01em}
.site-card-link h3::after{content:"\2192";color:var(--site-accent)}
.site-card-link p{margin:0;color:var(--site-muted);font-size:.92rem}
.site-card{min-width:0;background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius);
padding:clamp(1.25rem,3vw,2rem);margin-bottom:1.85rem;overflow-wrap:anywhere}
.site-card h1{margin:0 0 .5rem;font-size:clamp(1.6rem,4vw,2.2rem);letter-spacing:-.026em}
.site-card h2{margin:0 0 .85rem;font-size:1.16rem}
.site-subtitle{margin:0 0 1.15rem;color:var(--site-muted);font-size:1.02rem}
.site-note{max-width:var(--site-measure);color:var(--site-muted)}
.site-unknown{font-style:italic;color:var(--site-muted)}
.site-prose p{margin:0 0 1rem;max-width:var(--site-measure)}
.site-prose p:last-child{margin-bottom:0}
.site-transparency h2{margin:0 0 .5rem}
.site-transparency .site-facts{margin:.9rem 0 1.3rem}
.site-actions{display:flex;flex-wrap:wrap;gap:.65rem;margin:1.75rem 0 0}
.site-header .site-actions{margin:0}
.site-button{display:inline-flex;align-items:center;justify-content:center;min-height:44px;max-width:100%;
padding:.65rem 1.15rem;border:1px solid var(--site-border-strong);border-radius:var(--site-radius-sm);
background:var(--site-surface);color:var(--site-text);font-size:.92rem;font-weight:600;text-decoration:none;
text-align:center;overflow-wrap:anywhere}
.site-button:hover{border-color:var(--site-accent);color:var(--site-accent)}
.site-button.alt{background:var(--site-primary);color:var(--site-primary-text);border-color:var(--site-primary);
box-shadow:var(--site-raise)}
.site-button.alt:hover{background:var(--site-accent);color:var(--site-accent-text);border-color:var(--site-accent)}
.site-metrics{display:flex;flex-wrap:wrap;gap:1px;margin:0 0 1.4rem;padding:1px;background:var(--site-border);
border-radius:var(--site-radius);overflow:hidden}
.site-metric{display:flex;flex:1 1 11.5rem;flex-direction:column;min-width:0;min-height:6rem;padding:.95rem 1rem;
background:var(--site-surface-2);border:0;border-radius:0}
.site-metric dt{color:var(--site-muted);font-size:.72rem;font-family:var(--site-mono);letter-spacing:.1em;text-transform:uppercase}
.site-metric dd{margin:auto 0 0;font-size:1.45rem;font-weight:700;font-variant-numeric:tabular-nums;
font-family:var(--site-mono);letter-spacing:-.02em}
.site-table-wrap{width:100%;max-width:100%;min-width:0;overflow-x:auto;overscroll-behavior-x:contain;
-webkit-overflow-scrolling:touch;margin:.85rem 0 1.15rem;border:1px solid var(--site-border);
border-radius:var(--site-radius);background:var(--site-surface)}
.site-table-wrap table{width:100%;min-width:38rem;border-collapse:collapse;background:transparent;font-variant-numeric:tabular-nums}
.site-facts table{min-width:0}
.site-facts th{text-transform:none;font-size:.9rem;color:var(--site-text);font-weight:600;font-family:var(--site-font);letter-spacing:0}
.site-fact-table table{min-width:34rem}
.site-directory-table table{min-width:38rem}
.site-directory-table th[scope=row]{font-family:var(--site-font);font-size:.95rem;font-weight:600;
letter-spacing:0;text-transform:none;color:var(--site-text)}
.site-directory-table th[scope=row] a{display:flex;align-items:center;min-height:44px;color:inherit;text-decoration:none}
.site-block-link{display:flex;align-items:center;width:max-content;max-width:100%;min-height:44px}
.site-compare-facts table{min-width:36rem}
.site-benchmark-table table{min-width:30rem}
.site-compare-benchmarks table{min-width:34rem}
.site-fact-table th[scope=row],.site-compare-facts th[scope=row]{width:11rem;font-family:var(--site-mono);
font-size:.68rem;font-weight:700;letter-spacing:.1em;text-transform:uppercase;color:var(--site-muted)}
.site-fact-table td:nth-child(2),.site-compare-facts td:nth-child(2),.site-compare-facts td:nth-child(3),
.site-benchmark-table td:nth-child(2),.site-compare-benchmarks td:nth-child(3){font-family:var(--site-mono);
font-size:1.02rem;font-weight:700;font-variant-numeric:tabular-nums;letter-spacing:-.01em}
.site-fact-table td:nth-child(3),.site-fact-table td:nth-child(4),.site-compare-facts td:nth-child(4),
.site-benchmark-table td:nth-child(3),.site-benchmark-table td:nth-child(4),
.site-compare-benchmarks td:nth-child(4),.site-compare-benchmarks td:nth-child(5){color:var(--site-muted);
font-size:.88rem}
.site-table-wrap th,.site-table-wrap td{padding:.65rem .8rem;border-bottom:1px solid var(--site-border);text-align:left;
vertical-align:top;overflow-wrap:anywhere}
.site-table-wrap th{background:var(--site-surface-2);color:var(--site-muted);font-family:var(--site-mono);
font-size:.7rem;font-weight:700;letter-spacing:.1em;text-transform:uppercase}
.site-table-wrap th[scope="row"]{overflow-wrap:break-word}
.site-table-wrap thead th{white-space:nowrap}
.site-table-wrap thead tr>:first-child{position:sticky;left:0;z-index:3;background:var(--site-surface-2);box-shadow:1px 0 0 var(--site-border)}
.site-table-wrap tbody tr>:first-child{position:sticky;left:0;z-index:1;background:var(--site-surface);box-shadow:1px 0 0 var(--site-border)}
.site-table-wrap tbody tr:hover>:first-child{background:var(--site-surface-2)}
/* A table with many named columns keeps each value whole: the shared
   break-anywhere rule would break every value inside a word once the
   columns are narrow, and this table already scrolls. */
.site-request-log th,.site-request-log td{overflow-wrap:normal;word-break:normal}
.site-directory-table td{overflow-wrap:normal;word-break:normal}
.site-table-wrap tbody tr:last-child td{border-bottom:0}
.site-table-wrap tbody tr:hover{background:var(--site-surface-2)}
.site-chart-wrap{width:100%;max-width:100%;min-width:0;overflow-x:auto;overscroll-behavior-x:contain;
-webkit-overflow-scrolling:touch;margin:.85rem 0 1.15rem}
.site-plans{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,17rem),1fr));gap:1rem;margin:1.85rem 0 2.35rem}
.site-plan{display:flex;flex-direction:column;gap:.75rem;min-width:0;padding:1.3rem 1.35rem;background:var(--site-surface);
border:1px solid var(--site-border);border-radius:var(--site-radius)}
.site-plan h2{margin:0;font-size:1.12rem}
.site-plan-price{display:flex;flex-wrap:wrap;align-items:baseline;gap:.35rem;margin:0;font-family:var(--site-mono);color:var(--site-text)}
.site-plan-amount{font-size:2rem;font-weight:700;line-height:1;font-variant-numeric:tabular-nums;letter-spacing:-.03em}
.site-plan-currency,.site-plan-interval{font-size:.74rem;color:var(--site-muted);letter-spacing:.08em;text-transform:uppercase}
.site-plan-copy{margin:0;color:var(--site-muted)}
.site-plan-limits{display:grid;gap:.45rem;margin:0;padding:0;list-style:none}
.site-plan-limits li{position:relative;padding-left:.9rem;color:var(--site-muted)}
.site-plan-limits li::before{content:"";position:absolute;left:0;top:.66em;width:.4rem;height:1px;background:var(--site-accent)}
.site-plan .site-button{margin-top:auto}
.site-rates{margin-top:2.35rem}
.site-rate-bound{font-family:var(--site-mono);font-size:.66rem;letter-spacing:.08em;text-transform:uppercase;color:var(--site-accent)}
.site-main form p{margin:.95rem 0}
.site-main label{font-weight:600}
.site-main input{width:100%;max-width:30rem;min-height:44px;padding:.6rem .7rem;border:1px solid var(--site-border-strong);
border-radius:var(--site-radius-sm);background:var(--site-surface);color:var(--site-text);font:inherit}
.site-main button{min-height:44px;padding:.65rem 1.15rem;border:1px solid var(--site-primary);border-radius:var(--site-radius-sm);
background:var(--site-primary);color:var(--site-primary-text);font:inherit;font-weight:700;cursor:pointer}
.site-main select,.site-main textarea{width:100%;max-width:30rem;min-height:44px;padding:.6rem .7rem;
border:1px solid var(--site-border-strong);border-radius:var(--site-radius-sm);background:var(--site-surface);
color:var(--site-text);font:inherit}
.site-main textarea{resize:vertical}
/* The member surface's own forms: the label sits above its control, and a
   checkbox stays a checkbox rather than becoming a full-width field. */
.form-stack{display:grid;gap:1rem;min-width:0}
.form-field{display:grid;gap:.4rem;min-width:0}
.form-field>label{display:block;margin:0;color:var(--site-text);font-weight:600}
.form-field input,.form-field select,.form-field textarea{width:100%;max-width:none;min-width:0}
.field-help{margin:0;color:var(--site-muted);font-size:.86rem}
.site-main form.site-form label{display:block;margin:0 0 .4rem}
.site-main form.site-form input[type=checkbox]{width:auto;min-height:0;margin-right:.45rem;vertical-align:middle}
.site-main .status{padding:.75rem .9rem;border-left:var(--site-step) solid var(--site-accent);background:var(--site-surface-2);
border-radius:0 var(--site-radius-sm) var(--site-radius-sm) 0}
.site-footer{margin-top:3.25rem;padding:2rem 0 2.75rem;border-top:1px solid var(--site-border);
display:grid;grid-template-columns:minmax(0,1.6fr) repeat(3,minmax(0,1fr));gap:1.85rem;font-size:.88rem;color:var(--site-muted)}
.site-footer-brand{display:block;font-weight:700;font-size:.95rem;letter-spacing:-.01em;color:var(--site-text)}
.site-footer-tagline{display:block;margin-top:.35rem}
.site-footer-col{display:flex;flex-direction:column;gap:.4rem;min-width:0}
.site-footer-heading{margin:0 0 .2rem;font-size:.7rem;font-weight:700;letter-spacing:.14em;
text-transform:uppercase;color:var(--site-text)}
.site-footer-links{display:flex;flex-direction:column;gap:.4rem}
.site-footer a{color:var(--site-muted);text-decoration:none}
.site-footer a:hover{color:var(--site-accent)}
.site-docs{display:grid;grid-template-columns:minmax(0,15rem) minmax(0,1fr);gap:2rem;align-items:start}
.site-docs-nav{padding:1rem 1.05rem;background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius)}
.site-docs-nav-title{margin:0 0 .65rem;color:var(--site-muted);font-size:.68rem;font-family:var(--site-mono);font-weight:700;
letter-spacing:.14em;text-transform:uppercase}
.site-docs-nav ul{margin:0;padding:0;list-style:none;display:flex;flex-direction:column;gap:.1rem}
.site-docs-nav a{display:block;padding:.5rem .6rem;color:var(--site-text);font-size:.93rem;text-decoration:none;
border-radius:var(--site-radius-sm)}
.site-docs-nav a:hover{background:var(--site-surface-2)}
.site-docs-nav a[aria-current=page]{background:var(--site-surface-2);color:var(--site-accent);font-weight:600}
.site-docs-body{min-width:0}
.site-doc-section{margin:0 0 1.85rem}
.site-doc-section h2{margin:0 0 .6rem;font-size:1.12rem}
.site-doc-section p{margin:0 0 .85rem;max-width:var(--site-measure)}
.site-list{margin:0 0 .85rem;padding-left:1.15rem}
.site-list li{margin:.25rem 0}
.site-quote{margin:0 0 1rem;padding:.35rem 0 .35rem 1rem;border-left:var(--site-step) solid var(--site-border-strong);
color:var(--site-muted);max-width:var(--site-measure)}
.site-rule{border:0;border-top:1px solid var(--site-border);margin:1.6rem 0}
.site-code{margin:0 0 1rem;padding:1rem 1.1rem;background:var(--site-surface-2);border:1px solid var(--site-border);
border-radius:var(--site-radius);overflow-x:auto;font-family:var(--site-mono);font-size:.84rem;line-height:1.6;white-space:pre}
.site-code code{font:inherit}
.site-chart{display:block;width:100%;height:auto;margin:0 0 .85rem;overflow:visible}
.site-chart-grid line{stroke:var(--site-border);stroke-width:1;stroke-dasharray:2 5}
.site-chart-grid text,.site-chart-axis text{fill:var(--site-muted);font-family:var(--site-mono);font-size:12px;
font-variant-numeric:tabular-nums}
.site-chart-axis line{stroke:var(--site-border-strong);stroke-width:1;stroke-dasharray:1 4}
.site-chart-axis text{text-anchor:middle}
.site-chart-series{fill:none;stroke:var(--chart-1);stroke-width:1.8;stroke-linejoin:round;
stroke-linecap:round}
.site-chart-series-dot{fill:var(--chart-1);stroke:none}
.site-chart-area-stop-0{stop-color:var(--chart-1);stop-opacity:.34}
.site-chart-area-stop-1{stop-color:var(--chart-1);stop-opacity:0}
.site-chart-bar{fill:var(--site-muted);opacity:.5}

.site-chart-seg-0{fill:var(--chart-1)}
.site-chart-seg-1{fill:var(--chart-2)}
.site-chart-seg-2{fill:var(--chart-3)}
.site-chart-seg-3{fill:var(--chart-4)}
.site-chart-seg-4{fill:var(--chart-5)}
.site-chart-other{fill:var(--chart-6)}
.site-legend{display:flex;flex-wrap:wrap;gap:.4rem;margin:0 0 1.15rem;padding:0;list-style:none;
font-size:.8rem;color:var(--site-muted)}
.site-legend li{display:flex;align-items:center;gap:.5rem;min-width:0;max-width:100%;overflow-wrap:anywhere;
padding:.38rem .68rem;border:1px solid var(--site-border);border-radius:var(--site-radius-sm);
background:var(--site-surface-2)}
.site-legend-item-total{border-style:dashed}
.site-swatch{width:.65rem;height:.65rem;border-radius:2px;flex:0 0 auto}
.site-swatch-total{width:1rem;height:0;border-radius:0;border-top:2px solid var(--site-text);background:none}
.site-swatch-0{background:var(--chart-1)}
.site-swatch-1{background:var(--chart-2)}
.site-swatch-2{background:var(--chart-3)}
.site-swatch-3{background:var(--chart-4)}
.site-swatch-4{background:var(--chart-5)}
.site-swatch-other{background:var(--chart-6)}
.site-metric-control{display:flex;flex-wrap:wrap;align-items:center;gap:.5rem .8rem;margin:0 0 1.25rem;min-width:0}
.site-metric-control-title{color:var(--site-muted);font-family:var(--site-mono);font-size:.72rem;
font-weight:700;letter-spacing:.1em;text-transform:uppercase}
.site-metric-control-options{display:flex;flex-wrap:wrap;gap:.5rem;min-width:0}
.site-main input.site-metric-choice{position:absolute;width:1px;height:1px;min-height:0;margin:-1px;padding:0;
border:0;background:transparent;overflow:hidden;clip:rect(0 0 0 0);clip-path:inset(50%);white-space:nowrap;
pointer-events:none}
.site-metric-label{display:inline-flex;align-items:center;justify-content:center;min-height:44px;
padding:.5rem 1rem;border:1px solid var(--site-border-strong);border-radius:999px;
background:var(--site-surface-2);color:var(--site-muted);font-size:.88rem;font-weight:600;cursor:pointer;
user-select:none;white-space:nowrap}
.site-metric-label:hover{border-color:var(--site-accent);color:var(--site-text)}
.site-metric-choice:checked+.site-metric-label{background:var(--site-accent);border-color:var(--site-accent);
color:var(--site-accent-text)}
.site-metric-choice:focus-visible+.site-metric-label{outline:2px solid var(--site-accent);outline-offset:3px}
.site-window{min-width:0}
.site-window-control{display:flex;flex-wrap:wrap;align-items:center;gap:.5rem .8rem;margin:0 0 1.25rem;min-width:0}
.site-period-control{display:grid;grid-template-columns:repeat(2,minmax(0,1fr)) auto;align-items:end;gap:.6rem;margin:0 0 1.25rem;min-width:0}
.site-period-control-single{grid-template-columns:minmax(0,1fr) auto}
.site-period-field{display:grid;grid-template-columns:max-content minmax(0,1fr);align-items:center;gap:.5rem;min-width:0}
.site-period-field label{white-space:nowrap}
.site-period-control label{color:var(--site-muted);font-family:var(--site-mono);font-size:.72rem;font-weight:700;letter-spacing:.1em;text-transform:uppercase}
.site-period-control select,.site-period-submit{min-height:44px;padding:.5rem .8rem;border:1px solid var(--site-border-strong);border-radius:var(--site-radius);background:var(--site-surface-2);color:var(--site-text);font:inherit}
.site-period-submit{font-weight:600;cursor:pointer}
.site-period-control :focus-visible{outline:2px solid var(--site-accent);outline-offset:3px}
.site-window-control-title{color:var(--site-muted);font-family:var(--site-mono);font-size:.72rem;
font-weight:700;letter-spacing:.1em;text-transform:uppercase}
.site-window-control-options{display:flex;flex-wrap:wrap;gap:.5rem;min-width:0}
.site-main input.site-window-choice{position:absolute;width:1px;height:1px;min-height:0;margin:-1px;padding:0;
border:0;background:transparent;overflow:hidden;clip:rect(0 0 0 0);clip-path:inset(50%);white-space:nowrap;
pointer-events:none}
.site-window-label{display:inline-flex;align-items:center;justify-content:center;min-height:44px;
padding:.5rem 1rem;border:1px solid var(--site-border-strong);border-radius:999px;
background:var(--site-surface-2);color:var(--site-muted);font-size:.88rem;font-weight:600;cursor:pointer;
user-select:none;white-space:nowrap}
.site-window-label:hover{border-color:var(--site-accent);color:var(--site-text)}
.site-window-choice:checked+.site-window-label{background:var(--site-accent);border-color:var(--site-accent);
color:var(--site-accent-text)}
.site-window-choice:focus-visible+.site-window-label{outline:2px solid var(--site-accent);outline-offset:3px}
.site-window-panels{min-width:0}
.site-window-panel{display:none;min-width:0}
.site-window:has(#site-stats-window-day:checked) .site-window-panel-day{display:block}
.site-window:has(#site-stats-window-week:checked) .site-window-panel-week{display:block}
.site-window:has(#site-stats-window-month:checked) .site-window-panel-month{display:block}
.site-panels{min-width:0}
.site-panel{display:none;min-width:0}
.site-traffic:has(#site-stats-metric-requests:checked) .site-panel-requests{display:block}
.site-traffic:has(#site-stats-metric-errors:checked) .site-panel-errors{display:block}
.site-traffic:has(#site-stats-metric-input:checked) .site-panel-input{display:block}
.site-traffic:has(#site-stats-metric-output:checked) .site-panel-output{display:block}
.site-chart-hit{fill:transparent;pointer-events:all}
.site-chart-col{cursor:pointer}
.site-chart-tip{opacity:0;pointer-events:none}
.site-chart-col:hover .site-chart-tip,.site-chart-col:focus .site-chart-tip{opacity:1}
.site-chart-tip-bg{fill:var(--site-surface-2);stroke:var(--site-border-strong);stroke-width:1}
.site-chart-tip-title{fill:var(--site-text);font-size:13px;font-weight:700}
.site-chart-tip-total{fill:var(--site-accent);font-size:13px;font-weight:600}
.site-chart-tip-line{fill:var(--site-muted);font-size:12px}
.site-aligned table{min-width:52rem}
.site-caption{padding:.75rem .8rem;color:var(--site-muted);font-size:.82rem;text-align:left}
.site-aligned th,.site-aligned td{white-space:nowrap}
.site-aligned-total{font-weight:700}
.site-share-cell{white-space:nowrap}
.site-share{display:inline-block;width:4.5rem;height:.55rem;border-radius:999px;background:var(--site-surface-2);
overflow:hidden;vertical-align:middle}
.site-share-fill{display:block;height:100%;background:var(--site-accent)}
.site-share-value{margin-left:.45rem;color:var(--site-muted);font-variant-numeric:tabular-nums}
.site-legend-name{color:var(--site-text)}
.site-legend-item-other .site-legend-name{color:var(--site-muted)}
.site-legend-value{margin-left:.15rem;color:var(--site-muted);font-variant-numeric:tabular-nums}
.site-panel:has(.site-aligned-col-0:hover) .site-chart-seg:not(.site-chart-seg-0),
.site-panel:has(.site-legend-item-0:hover) .site-chart-seg:not(.site-chart-seg-0),
.site-panel:has(.site-aligned-col-1:hover) .site-chart-seg:not(.site-chart-seg-1),
.site-panel:has(.site-legend-item-1:hover) .site-chart-seg:not(.site-chart-seg-1),
.site-panel:has(.site-aligned-col-2:hover) .site-chart-seg:not(.site-chart-seg-2),
.site-panel:has(.site-legend-item-2:hover) .site-chart-seg:not(.site-chart-seg-2),
.site-panel:has(.site-aligned-col-3:hover) .site-chart-seg:not(.site-chart-seg-3),
.site-panel:has(.site-legend-item-3:hover) .site-chart-seg:not(.site-chart-seg-3),
.site-panel:has(.site-aligned-col-4:hover) .site-chart-seg:not(.site-chart-seg-4),
.site-panel:has(.site-legend-item-4:hover) .site-chart-seg:not(.site-chart-seg-4),
.site-panel:has(.site-legend-item-other:hover) .site-chart-seg:not(.site-chart-other){opacity:.3}
.site-panel:has(.site-chart-col-0:hover) .site-aligned-row-0,
.site-panel:has(.site-chart-col-1:hover) .site-aligned-row-1,
.site-panel:has(.site-chart-col-2:hover) .site-aligned-row-2,
.site-panel:has(.site-chart-col-3:hover) .site-aligned-row-3,
.site-panel:has(.site-chart-col-4:hover) .site-aligned-row-4,
.site-panel:has(.site-chart-col-5:hover) .site-aligned-row-5,
.site-panel:has(.site-chart-col-6:hover) .site-aligned-row-6,
.site-panel:has(.site-chart-col-7:hover) .site-aligned-row-7{background:var(--site-surface-2)}
.site-window-panel-month:has(.site-aligned-col-0:hover) .site-chart-seg:not(.site-chart-seg-0),
.site-window-panel-month:has(.site-aligned-col-1:hover) .site-chart-seg:not(.site-chart-seg-1),
.site-window-panel-month:has(.site-aligned-col-2:hover) .site-chart-seg:not(.site-chart-seg-2),
.site-window-panel-month:has(.site-aligned-col-3:hover) .site-chart-seg:not(.site-chart-seg-3),
.site-window-panel-month:has(.site-aligned-col-4:hover) .site-chart-seg:not(.site-chart-seg-4){opacity:.3}
.site-window-panel-month:has(.site-chart-col-0:hover) .site-aligned-row-0,
.site-window-panel-month:has(.site-chart-col-1:hover) .site-aligned-row-1,
.site-window-panel-month:has(.site-chart-col-2:hover) .site-aligned-row-2,
.site-window-panel-month:has(.site-chart-col-3:hover) .site-aligned-row-3,
.site-window-panel-month:has(.site-chart-col-4:hover) .site-aligned-row-4,
.site-window-panel-month:has(.site-chart-col-5:hover) .site-aligned-row-5,
.site-window-panel-month:has(.site-chart-col-6:hover) .site-aligned-row-6,
.site-window-panel-month:has(.site-chart-col-7:hover) .site-aligned-row-7,
.site-window-panel-month:has(.site-chart-col-8:hover) .site-aligned-row-8,
.site-window-panel-month:has(.site-chart-col-9:hover) .site-aligned-row-9,
.site-window-panel-month:has(.site-chart-col-10:hover) .site-aligned-row-10,
.site-window-panel-month:has(.site-chart-col-11:hover) .site-aligned-row-11,
.site-window-panel-month:has(.site-chart-col-12:hover) .site-aligned-row-12,
.site-window-panel-month:has(.site-chart-col-13:hover) .site-aligned-row-13,
.site-window-panel-month:has(.site-chart-col-14:hover) .site-aligned-row-14,
.site-window-panel-month:has(.site-chart-col-15:hover) .site-aligned-row-15,
.site-window-panel-month:has(.site-chart-col-16:hover) .site-aligned-row-16,
.site-window-panel-month:has(.site-chart-col-17:hover) .site-aligned-row-17,
.site-window-panel-month:has(.site-chart-col-18:hover) .site-aligned-row-18,
.site-window-panel-month:has(.site-chart-col-19:hover) .site-aligned-row-19,
.site-window-panel-month:has(.site-chart-col-20:hover) .site-aligned-row-20,
.site-window-panel-month:has(.site-chart-col-21:hover) .site-aligned-row-21,
.site-window-panel-month:has(.site-chart-col-22:hover) .site-aligned-row-22,
.site-window-panel-month:has(.site-chart-col-23:hover) .site-aligned-row-23,
.site-window-panel-month:has(.site-chart-col-24:hover) .site-aligned-row-24,
.site-window-panel-month:has(.site-chart-col-25:hover) .site-aligned-row-25,
.site-window-panel-month:has(.site-chart-col-26:hover) .site-aligned-row-26,
.site-window-panel-month:has(.site-chart-col-27:hover) .site-aligned-row-27,
.site-window-panel-month:has(.site-chart-col-28:hover) .site-aligned-row-28,
.site-window-panel-month:has(.site-chart-col-29:hover) .site-aligned-row-29,
.site-window-panel-month:has(.site-chart-col-30:hover) .site-aligned-row-30{background:var(--site-surface-2)}
.site-period-panel:has(.site-chart-col-0:is(:hover,:focus)) .site-aligned-row-0,
.site-period-panel:has(.site-chart-col-1:is(:hover,:focus)) .site-aligned-row-1,
.site-period-panel:has(.site-chart-col-2:is(:hover,:focus)) .site-aligned-row-2,
.site-period-panel:has(.site-chart-col-3:is(:hover,:focus)) .site-aligned-row-3,
.site-period-panel:has(.site-chart-col-4:is(:hover,:focus)) .site-aligned-row-4,
.site-period-panel:has(.site-chart-col-5:is(:hover,:focus)) .site-aligned-row-5,
.site-period-panel:has(.site-chart-col-6:is(:hover,:focus)) .site-aligned-row-6,
.site-period-panel:has(.site-chart-col-7:is(:hover,:focus)) .site-aligned-row-7,
.site-period-panel:has(.site-chart-col-8:is(:hover,:focus)) .site-aligned-row-8,
.site-period-panel:has(.site-chart-col-9:is(:hover,:focus)) .site-aligned-row-9,
.site-period-panel:has(.site-chart-col-10:is(:hover,:focus)) .site-aligned-row-10,
.site-period-panel:has(.site-chart-col-11:is(:hover,:focus)) .site-aligned-row-11,
.site-period-panel:has(.site-chart-col-12:is(:hover,:focus)) .site-aligned-row-12,
.site-period-panel:has(.site-chart-col-13:is(:hover,:focus)) .site-aligned-row-13,
.site-period-panel:has(.site-chart-col-14:is(:hover,:focus)) .site-aligned-row-14,
.site-period-panel:has(.site-chart-col-15:is(:hover,:focus)) .site-aligned-row-15,
.site-period-panel:has(.site-chart-col-16:is(:hover,:focus)) .site-aligned-row-16,
.site-period-panel:has(.site-chart-col-17:is(:hover,:focus)) .site-aligned-row-17,
.site-period-panel:has(.site-chart-col-18:is(:hover,:focus)) .site-aligned-row-18,
.site-period-panel:has(.site-chart-col-19:is(:hover,:focus)) .site-aligned-row-19,
.site-period-panel:has(.site-chart-col-20:is(:hover,:focus)) .site-aligned-row-20,
.site-period-panel:has(.site-chart-col-21:is(:hover,:focus)) .site-aligned-row-21,
.site-period-panel:has(.site-chart-col-22:is(:hover,:focus)) .site-aligned-row-22,
.site-period-panel:has(.site-chart-col-23:is(:hover,:focus)) .site-aligned-row-23,
.site-period-panel:has(.site-chart-col-24:is(:hover,:focus)) .site-aligned-row-24,
.site-period-panel:has(.site-chart-col-25:is(:hover,:focus)) .site-aligned-row-25,
.site-period-panel:has(.site-chart-col-26:is(:hover,:focus)) .site-aligned-row-26,
.site-period-panel:has(.site-chart-col-27:is(:hover,:focus)) .site-aligned-row-27,
.site-period-panel:has(.site-chart-col-28:is(:hover,:focus)) .site-aligned-row-28,
.site-period-panel:has(.site-chart-col-29:is(:hover,:focus)) .site-aligned-row-29,
.site-period-panel:has(.site-chart-col-30:is(:hover,:focus)) .site-aligned-row-30{background:var(--site-surface-2)}
.site-leaderboard-section .site-leaderboard{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,15rem),1fr));gap:.75rem;margin:0;padding:0;list-style:none}
.site-leaderboard-item{display:grid;grid-template-columns:auto minmax(0,1fr);gap:.2rem .65rem;align-items:baseline;
min-width:0;padding:.9rem 1rem;background:var(--site-surface-2);border:1px solid var(--site-border);
border-radius:var(--site-radius)}
.site-leaderboard-rank{color:var(--site-muted);font-family:var(--site-mono);font-size:.68rem;letter-spacing:.14em}
.site-leaderboard-model{font-weight:700;font-size:.98rem;overflow-wrap:anywhere}
.site-leaderboard-tokens{grid-column:1/-1;font-family:var(--site-mono);font-size:1.3rem;font-weight:700;
font-variant-numeric:tabular-nums;letter-spacing:-.02em}
.site-leaderboard-change{grid-column:1/-1;color:var(--site-muted);font-family:var(--site-mono);font-size:.78rem;
letter-spacing:.02em}
.site-leaderboard-share{grid-column:1/-1;display:flex;align-items:center;gap:.45rem}
.site-leaderboard-facts{grid-column:1/-1;color:var(--site-muted);font-size:.78rem;line-height:1.55}
.site-benchmark{margin:0 0 1.35rem}
.site-benchmark:last-child{margin-bottom:0}
.site-benchmark h3{margin:0 0 .55rem;font-size:.95rem;font-weight:700;letter-spacing:-.01em}
.site-methodology .site-facts th[scope="row"]{width:11rem}
.site-model-table table{min-width:74rem}
.site-model-table th,.site-model-table td{white-space:nowrap}
.site-page-body{max-width:var(--site-measure)}
@media(min-width:52.0625rem){
 .site-docs-nav{position:sticky;top:1.25rem;box-shadow:var(--site-shadow)}
}
@media(min-width:40.0625rem){
 .site-metrics:has(>.site-metric:nth-child(11):last-child){display:grid;grid-template-columns:repeat(4,minmax(0,1fr))}
}
@media(max-width:62rem){
 .site-hero-grid{grid-template-columns:1fr}
 .site-pipeline{grid-template-columns:1fr}
 .site-pipeline-arrow{justify-content:flex-start;padding-left:.5rem;transform:rotate(90deg)}
 .site-cards{grid-template-columns:repeat(2,minmax(0,1fr))}
 .site-footer{grid-template-columns:repeat(2,minmax(0,1fr))}
}
@media(max-width:52rem){
 .site-docs{grid-template-columns:1fr}
 .site-docs-nav ul{flex-direction:row;flex-wrap:wrap}
 .site-docs-nav a{border-left:0;padding:.4rem .55rem}
 .site-spec-item{border-left:0;padding-left:0}
 .site-spec-item+.site-spec-item{border-top:1px solid var(--site-border);padding-top:.8rem;margin-top:.5rem}
}
@media(max-width:40rem){
 .site-cards{grid-template-columns:1fr}
 .site-metrics{display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}
 .site-metric:last-child:nth-child(odd){grid-column:1/-1}
 .site-period-control{grid-template-columns:minmax(0,1fr)}
 .site-period-field{grid-template-columns:minmax(0,1fr)}
 .site-period-control .site-period-submit{width:100%}
 .site-header{flex-wrap:nowrap;gap:.5rem;padding-block:.65rem}
 .site-brand-text{flex:1 1 auto}
 .site-tagline{display:none}
 .site-header .site-actions{flex:0 0 auto;flex-direction:row;align-items:center;gap:.35rem}
 .site-header .site-button{padding:.5rem .55rem;font-size:.84rem}
 .site-nav{gap:0;margin-bottom:1rem;padding-bottom:.15rem}
 .site-nav a{padding-inline:.55rem}
 .site-footer{grid-template-columns:1fr}
 .site-footer-links a,.site-docs-nav a{display:flex;align-items:center;min-height:44px}
 .site-skip{display:flex;align-items:center;min-height:44px}
 .site-brand{display:flex;align-items:center;min-height:44px}
 .site-doc-facts{max-width:100%;overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
 .site-doc-facts table{min-width:min-content}
 .site-doc-facts th,.site-doc-facts td{overflow-wrap:normal;word-break:normal}
 .site-chart-wrap{max-width:100%;overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
 .site-chart{min-width:960px}
 .site-metric-control{flex-direction:column;align-items:flex-start;gap:.5rem}
 .site-metric-control-options{flex-wrap:nowrap;max-width:100%;overflow-x:auto;
 overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch;padding-bottom:.15rem}
 .site-metric-label{flex:0 0 auto}
 .site-window-control{flex-direction:column;align-items:flex-start;gap:.5rem}
 .site-window-control-options{flex-wrap:nowrap;max-width:100%;overflow-x:auto;
 overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch;padding-bottom:.15rem}
 .site-window-label{flex:0 0 auto}
 .site-nav:after{content:"";position:sticky;right:0;z-index:1;flex:0 0 2.5rem;margin-left:-2.5rem;
 background:linear-gradient(90deg,transparent,var(--site-page));pointer-events:none}
 .site-nav a:focus-visible{scroll-margin-inline-end:2.5rem}
 .site-band{padding:1.5rem 1rem}
 .site-hero{padding:1.5rem 1rem}
 .site-actions{flex-direction:column;align-items:stretch}
}
@media(max-width:26rem){
 .site-metrics{grid-template-columns:repeat(2,minmax(0,1fr))}
 .site-actions{gap:.5rem}
 .site-card{padding:1rem}
}
@media (prefers-reduced-motion: no-preference){
a{transition:color .16s ease}
.site-nav a{transition:color .16s ease,background-color .16s ease}
.site-card-link{transition:border-color .16s ease,background-color .16s ease}
.site-button{transition:border-color .16s ease,background-color .16s ease,color .16s ease}
.site-chart-seg,.site-chart-tip{transition:opacity .12s ease}
.site-metric-label,.site-window-label{transition:border-color .16s ease,background-color .16s ease,color .16s ease}
@keyframes site-rise{from{opacity:0;transform:translateY(8px)}to{opacity:1;transform:none}}
.site-hero-lead{animation:site-rise .45s cubic-bezier(.2,.7,.3,1) both}
}
@media (prefers-reduced-motion: reduce){
*{transition:none!important}
}
"#;

/// One operator-supplied image.
#[derive(Clone)]
pub struct BrandAsset {
    pub bytes: Arc<[u8]>,
    pub media_type: &'static str,
    /// The first eight hexadecimal characters of the sha256 of the bytes.
    pub digest: String,
}

impl std::fmt::Debug for BrandAsset {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BrandAsset")
            .field("media_type", &self.media_type)
            .field("digest", &self.digest)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// The immutable branding snapshot a published generation carries.
#[derive(Clone, Debug)]
pub struct PublicSiteBranding {
    pub brand_name: String,
    pub tagline: String,
    pub intro: String,
    pub pricing_copy: String,
    pub primary_color: String,
    pub accent_color: String,
    pub terms_url: String,
    pub privacy_url: String,
    pub logo: Option<BrandAsset>,
    pub favicon: Option<BrandAsset>,
    /// The digest over the whole resolved snapshot. A stale asset URL can
    /// never serve another generation's bytes.
    pub digest: String,
    /// Secret-free operator diagnostics, one per refused asset slot.
    pub diagnostics: Vec<String>,
}

/// Why an operator asset was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRefusal {
    /// The name carries a path separator.
    PathSeparator,
    /// The name carries a parent-directory sequence.
    PathTraversal,
    /// The name is hidden.
    HiddenName,
    /// The name is not the slot name.
    ForeignName,
    /// The extension is not on the allowlist.
    UnsupportedMediaType,
}

impl AssetRefusal {
    /// The secret-free reason a diagnostic reports.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::PathSeparator => "the name contains a path separator",
            Self::PathTraversal => "the name contains a parent-directory sequence",
            Self::HiddenName => "the name is hidden",
            Self::ForeignName => "the name is not the asset slot name",
            Self::UnsupportedMediaType => "the media type is not allowed",
        }
    }
}

/// Failures raised while resolving the branding snapshot.
///
/// The message names the operator's own directory, bounded, and never a file
/// content, a credential, or an environment value.
#[derive(Debug, thiserror::Error)]
pub enum PublicSiteError {
    #[error("public site asset directory is unavailable: {detail}")]
    AssetDirectory { detail: String },
}

/// The resolved branding without any operator asset.
pub fn default_for(config: &Config) -> PublicSiteBranding {
    let site = &config.public_site;
    let mut branding = PublicSiteBranding {
        brand_name: or_default(&site.brand_name, DEFAULT_BRAND_NAME),
        tagline: or_default(&site.tagline, DEFAULT_TAGLINE),
        intro: or_default(&site.intro, DEFAULT_INTRO),
        pricing_copy: or_default(&site.pricing_copy, DEFAULT_PRICING_COPY),
        // An unset colour stays empty. The console theme supplies it, and an
        // operator's explicit choice stays distinguishable from the theme's.
        primary_color: site.primary_color.trim().to_owned(),
        accent_color: site.accent_color.trim().to_owned(),
        terms_url: site.terms_url.trim().to_owned(),
        privacy_url: site.privacy_url.trim().to_owned(),
        logo: None,
        favicon: None,
        digest: String::new(),
        diagnostics: Vec::new(),
    };
    branding.digest = snapshot_digest(&branding);
    branding
}

/// Resolve the branding snapshot for a deployment profile.
///
/// A closed profile resolves to the embedded default without touching the
/// filesystem at all: no file is opened and no directory is listed.
pub fn resolve(
    config: &Config,
    profile: DeploymentProfile,
) -> Result<PublicSiteBranding, PublicSiteError> {
    if !profile.is_operator_public() {
        return Ok(default_for(config));
    }
    let mut branding = default_for(config);
    let Some(directory) = config.public_site.assets_dir.as_deref() else {
        return Ok(branding);
    };
    let names = list_asset_names(directory)?;
    let mut diagnostics = Vec::new();
    for slot in ASSET_SLOTS {
        match resolve_slot(Path::new(directory), slot, &names) {
            Ok(Some(asset)) => match slot {
                "logo" => branding.logo = Some(asset),
                _ => branding.favicon = Some(asset),
            },
            Ok(None) => {}
            Err(refusal) => {
                diagnostics.push(asset_diagnostic(slot, refusal));
            }
        }
    }
    branding.diagnostics = diagnostics;
    branding.digest = snapshot_digest(&branding);
    Ok(branding)
}

/// List the candidate file names of the operator asset directory.
fn list_asset_names(directory: &str) -> Result<Vec<String>, PublicSiteError> {
    let path = Path::new(directory);
    let metadata = std::fs::metadata(path).map_err(|_| PublicSiteError::AssetDirectory {
        detail: format!(
            "the configured directory {} cannot be read",
            bounded_value(directory)
        ),
    })?;
    if !metadata.is_dir() {
        return Err(PublicSiteError::AssetDirectory {
            detail: format!(
                "the configured path {} is not a directory",
                bounded_value(directory)
            ),
        });
    }
    let entries = std::fs::read_dir(path).map_err(|_| PublicSiteError::AssetDirectory {
        detail: format!(
            "the configured directory {} cannot be listed",
            bounded_value(directory)
        ),
    })?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| PublicSiteError::AssetDirectory {
            detail: format!(
                "the configured directory {} cannot be listed",
                bounded_value(directory)
            ),
        })?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Resolve one slot's asset from the candidate names.
///
/// A refusal is reported for the first candidate that fails a rule; a later
/// acceptable candidate still wins, because a refused extra file is an
/// operator nuisance, not a reason to hide a working logo.
fn resolve_slot(
    directory: &Path,
    slot: &str,
    names: &[String],
) -> Result<Option<BrandAsset>, AssetRefusal> {
    let mut refusal: Option<AssetRefusal> = None;
    for name in names {
        if !is_slot_candidate(slot, name) {
            continue;
        }
        let media_type = match classify_asset_name(slot, name) {
            Ok(classified) => classified,
            Err(refused) => {
                refusal.get_or_insert(refused);
                continue;
            }
        };
        let path = directory.join(name);
        let Ok(metadata) = std::fs::metadata(&path) else {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        };
        if !metadata.is_file() {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        }
        if metadata.len() > ASSET_MAX_BYTES {
            refusal.get_or_insert(AssetRefusal::UnsupportedMediaType);
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        };
        let digest = short_digest(&bytes);
        return Ok(Some(BrandAsset {
            bytes: Arc::from(bytes.into_boxed_slice()),
            media_type,
            digest,
        }));
    }
    match refusal {
        Some(refused) => Err(refused),
        None => Ok(None),
    }
}

/// Whether a directory entry could name the slot's asset.
fn is_slot_candidate(slot: &str, name: &str) -> bool {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => name,
    };
    stem == slot || stem == format!(".{slot}")
}

/// Decide whether a candidate file name may serve a slot.
///
/// The rules are pure so they can be exercised directly: the name must be a
/// bare file name, must not traverse, must not be hidden, must be exactly the
/// slot name, and must carry an allowlisted extension.
pub fn classify_asset_name(slot: &str, candidate: &str) -> Result<&'static str, AssetRefusal> {
    if candidate.contains("..") {
        return Err(AssetRefusal::PathTraversal);
    }
    if candidate.contains('/') || candidate.contains('\\') {
        return Err(AssetRefusal::PathSeparator);
    }
    if candidate.starts_with('.') {
        return Err(AssetRefusal::HiddenName);
    }
    let Some((stem, extension)) = candidate.rsplit_once('.') else {
        return Err(AssetRefusal::UnsupportedMediaType);
    };
    if stem != slot {
        return Err(AssetRefusal::ForeignName);
    }
    ASSET_MEDIA_TYPES
        .iter()
        .find(|(allowed, _)| *allowed == extension)
        .map(|(_, media_type)| *media_type)
        .ok_or(AssetRefusal::UnsupportedMediaType)
}

/// The secret-free diagnostic one refused slot produces.
fn asset_diagnostic(slot: &str, refusal: AssetRefusal) -> String {
    format!(
        "public site {slot} asset was not applied: {}",
        refusal.reason()
    )
}

/// The operator value, or the embedded default when it is blank.
fn or_default(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Bound an operator-supplied value echoed in a diagnostic.
fn bounded_value(value: &str) -> String {
    if value.len() <= MAX_DIAGNOSTIC_VALUE_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_DIAGNOSTIC_VALUE_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &value[..end])
}

/// The first eight hexadecimal characters of the sha256 of the bytes.
fn short_digest(bytes: &[u8]) -> String {
    short_digest_of(&Sha256::digest(bytes))
}

/// The first eight hexadecimal characters of an already-computed digest.
fn short_digest_of(digest: &[u8]) -> String {
    let mut encoded = String::with_capacity(8);
    for byte in digest.iter().take(4) {
        encoded.push_str(&format!("{byte:02x}"));
    }
    encoded
}

/// The digest over the whole resolved snapshot.
fn snapshot_digest(branding: &PublicSiteBranding) -> String {
    let mut hasher = Sha256::new();
    for part in [
        branding.brand_name.as_str(),
        branding.tagline.as_str(),
        branding.intro.as_str(),
        branding.pricing_copy.as_str(),
        branding.primary_color.as_str(),
        branding.accent_color.as_str(),
        branding.terms_url.as_str(),
        branding.privacy_url.as_str(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    for asset in [branding.logo.as_ref(), branding.favicon.as_ref()] {
        match asset {
            Some(asset) => {
                hasher.update(asset.digest.as_bytes());
                hasher.update(asset.media_type.as_bytes());
            }
            None => {
                hasher.update(b"-");
            }
        }
        hasher.update([0u8]);
    }
    short_digest_of(&hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::{PublicSiteBranding, short_digest, snapshot_digest};

    #[test]
    fn a_short_digest_covers_the_whole_content() {
        assert_ne!(
            short_digest(b"<svg xmlns=\"/\"><rect/></svg>"),
            short_digest(b"<svg xmlns=\"/\"><circle/></svg>"),
        );
        assert_eq!(short_digest(b"same bytes"), short_digest(b"same bytes"));
        assert_eq!(short_digest(b"same bytes").len(), 8);
    }

    fn branding(tagline: &str) -> PublicSiteBranding {
        PublicSiteBranding {
            brand_name: "EggPool".to_owned(),
            tagline: tagline.to_owned(),
            intro: String::new(),
            pricing_copy: String::new(),
            primary_color: String::new(),
            accent_color: String::new(),
            terms_url: String::new(),
            privacy_url: String::new(),
            logo: None,
            favicon: None,
            digest: String::new(),
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn a_snapshot_digest_covers_the_whole_snapshot() {
        assert_ne!(
            snapshot_digest(&branding("same tagline")),
            snapshot_digest(&branding("renamed tagline")),
        );
    }
}
