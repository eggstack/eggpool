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
pub const SITE_CSS: &str = r#":root{
--site-page:#101213;
--site-surface:#212427;
--site-surface-2:#2d2f32;
--site-text:#e9ebed;
--site-muted:#9ca3ab;
--site-border:#2c3035;
--site-border-strong:#5e6973;
--site-primary:#eef0f2;
--site-primary-text:#000000;
--site-accent:#f39f3f;
--site-accent-text:#000000;
--site-shadow:4px 4px 0 #000000;
--site-grid:#22262a;
--site-bevel-light:#444749;
--site-bevel-dark:#17191b;
--site-pixel:2px;
--site-step:4px;
--site-max:72rem;
--site-measure:68ch;
--site-rhythm:clamp(2.25rem,5vw,3.5rem);
--site-font:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;
--site-mono:ui-monospace,SFMono-Regular,"SF Mono",Menlo,Consolas,"Liberation Mono",monospace;
--chart-1:#3b82f6;
--chart-2:#8b5cf6;
--chart-3:#10b981;
--chart-4:#f59e0b;
--chart-5:#ef4444;
--chart-6:#94a3b8;
--site-raise:inset 0 1px 0 var(--site-bevel-light),inset 0 -1px 0 var(--site-bevel-dark),var(--site-shadow);
}
*,*::before,*::after{box-sizing:border-box}
html{-webkit-text-size-adjust:100%;min-width:0}
body{margin:0;font-family:var(--site-font);font-size:17px;line-height:1.62;color:var(--site-text);
background-color:var(--site-page);overflow-wrap:anywhere;-webkit-font-smoothing:antialiased}
a{color:var(--site-accent);text-underline-offset:.18em}
a:hover{color:var(--site-text)}
h1,h2,h3{font-family:var(--site-font);font-weight:700;line-height:1.16;letter-spacing:-.02em;margin:0 0 .5rem}
p{margin:0 0 .9rem}
p:last-child{margin-bottom:0}
:focus-visible{outline:2px solid var(--site-accent);outline-offset:2px}
.site-skip{position:absolute;top:-3.5rem;left:1rem;z-index:5;padding:.55rem .9rem;background:var(--site-surface);
color:var(--site-text);border:1px solid var(--site-accent);font-family:var(--site-mono);font-size:.84rem;text-decoration:none}
.site-skip:focus{top:.75rem}
.site-shell{width:100%;max-width:var(--site-max);margin:0 auto;padding:0 clamp(1rem,4vw,1.5rem)}
.site-header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:1rem;
padding-block:clamp(1rem,3vw,1.35rem);min-width:0}
.site-identity{display:flex;align-items:center;gap:.7rem;min-width:0}
.site-logo{width:2.25rem;height:2.25rem;flex:0 0 auto;border:1px solid var(--site-border);background:var(--site-surface);object-fit:contain}
.site-brand-text{display:flex;flex-direction:column;min-width:0}
.site-brand{font-family:var(--site-mono);font-size:1.02rem;font-weight:700;margin:0;color:var(--site-text);text-decoration:none;letter-spacing:.01em}
.site-brand-text>.site-sprite{color:var(--site-accent)}
.site-tagline{margin:.1rem 0 0;color:var(--site-muted);font-size:.82rem}
.site-main{display:block;min-width:0}
.site-nav{display:flex;align-items:stretch;min-width:0;margin:0 0 1.25rem;background:var(--site-surface);
border:1px solid var(--site-border);overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
.site-nav a{display:inline-flex;align-items:center;flex:0 0 auto;min-height:44px;padding:0 .85rem;color:var(--site-text);
font-family:var(--site-mono);font-size:.82rem;font-weight:600;text-decoration:none;white-space:nowrap;border-right:1px solid var(--site-border)}
.site-nav a:last-child{border-right:0}
.site-nav a:hover{background:var(--site-surface-2);color:var(--site-accent)}
.site-nav.site-back{margin-bottom:1rem}
.site-legal-link{color:var(--site-accent);font-weight:600}
.site-band{background:var(--site-surface);padding:var(--site-rhythm) clamp(1.25rem,4vw,2.25rem);margin:0 0 1.75rem}
.site-band-grid{background-image:linear-gradient(var(--site-grid) 1px,transparent 1px),linear-gradient(90deg,var(--site-grid) 1px,transparent 1px);
background-size:16px 16px}
.site-band-head{margin:0 0 1.1rem}
.site-band-head h2{margin:0 0 .35rem;font-size:clamp(1.25rem,2.4vw,1.6rem)}
.site-band-head p{margin:0;max-width:var(--site-measure);color:var(--site-muted);font-size:.98rem}
.site-section{margin:0 0 1.75rem}
.site-section-head{margin:0 0 1rem}
.site-section-head h2{margin:0 0 .3rem;font-size:clamp(1.2rem,2.2vw,1.45rem)}
.site-section-head p{margin:0;max-width:var(--site-measure);color:var(--site-muted);font-size:.95rem}
.site-hero{margin:0 0 1.75rem;padding:clamp(1.25rem,4vw,2.5rem);background:var(--site-surface);
border:1px solid var(--site-border);box-shadow:var(--site-raise)}
.site-hero-grid{display:grid;grid-template-columns:minmax(0,1.02fr) minmax(0,.98fr);gap:clamp(1.25rem,4vw,2.5rem);align-items:center}
.site-hero-lead{min-width:0}
.site-eyebrow{display:flex;align-items:center;gap:.5rem;margin:0 0 .8rem;color:var(--site-accent);
font-family:var(--site-mono);font-size:.72rem;font-weight:700;letter-spacing:.14em;text-transform:uppercase}
.site-pip{width:.5rem;height:.5rem;background:var(--site-accent);flex:0 0 auto}
.site-display{margin:0 0 .7rem;font-size:clamp(2.1rem,4.2vw,3.4rem);line-height:1.04;letter-spacing:-.028em;text-wrap:balance}
.site-hero-subtitle{margin:0 0 .7rem;font-size:clamp(1.02rem,2vw,1.16rem);font-weight:600}
.site-hero-copy{margin:0;max-width:var(--site-measure);color:var(--site-muted);font-size:1.02rem}
.site-hero-copy p{margin:0 0 .7rem}
.site-hero-copy p:last-child{margin-bottom:0}
.site-intro{font-size:1.02rem}
.site-terminal{position:relative;overflow:hidden;min-width:0;background:var(--site-surface-2);
border:1px solid var(--site-border);box-shadow:var(--site-raise)}
.site-terminal::before{content:"";position:absolute;inset:0;pointer-events:none;z-index:0;
background:repeating-linear-gradient(0deg,rgba(0,0,0,.06) 0 1px,transparent 1px 4px)}
.site-terminal>*{position:relative;z-index:1}
.site-terminal-bar{display:flex;align-items:center;gap:.4rem;padding:.45rem .7rem;background:var(--site-page);
color:var(--site-muted);border-bottom:1px solid var(--site-border);font-family:var(--site-mono);font-size:.7rem;letter-spacing:.06em}
.site-terminal-dot{width:.45rem;height:.45rem;background:currentColor;opacity:.45;flex:0 0 auto}
.site-terminal-title{margin-left:auto;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.site-terminal-block{padding:.7rem .85rem;border-bottom:1px solid var(--site-border)}
.site-terminal-block:last-child{border-bottom:0}
.site-terminal-label{display:block;margin:0 0 .35rem;color:var(--site-accent);
font-family:var(--site-mono);font-size:.66rem;letter-spacing:.14em;text-transform:uppercase}
.site-terminal-body{margin:0;font-family:var(--site-mono);font-size:.8rem;line-height:1.55;color:var(--site-text);
white-space:pre-wrap;overflow-wrap:anywhere}
.site-terminal-body code{font:inherit}
.site-terminal-key{color:var(--site-accent);font-weight:700}
.site-terminal-response{color:var(--site-muted)}
.site-terminal-caret{display:inline-block;width:.4rem;height:.85rem;background:var(--site-accent);vertical-align:-.12rem;margin-left:.1rem}
.site-spec{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,13rem),1fr));margin:0}
.site-spec-item{padding:.4rem 1rem;border-left:1px solid var(--site-border);min-width:0}
.site-spec-item:first-child{border-left:0;padding-left:0}
.site-spec-term{display:block;color:var(--site-accent);font-family:var(--site-mono);font-size:.66rem;
letter-spacing:.14em;text-transform:uppercase}
.site-spec-value{display:block;margin-top:.3rem;font-family:var(--site-mono);font-size:.86rem;overflow-wrap:anywhere}
.site-ticker{position:relative;overflow:hidden;margin:0 0 1.75rem;border-block:1px solid var(--site-border);background:var(--site-surface)}
.site-ticker::before,.site-ticker::after{content:"";position:absolute;top:0;bottom:0;width:3rem;pointer-events:none;z-index:2}
.site-ticker::before{left:0;background:linear-gradient(90deg,var(--site-surface) 25%,transparent)}
.site-ticker::after{right:0;background:linear-gradient(270deg,var(--site-surface) 25%,transparent)}
.site-ticker-track{display:flex;padding:.5rem 0;white-space:nowrap;width:max-content;
font-family:var(--site-mono);font-size:.74rem;letter-spacing:.1em;color:var(--site-muted)}
.site-ticker-half{display:flex;gap:2.5rem;padding-right:2.5rem}
.site-ticker-item{display:inline-flex;align-items:center;gap:.5rem}
.site-ticker-item::before{content:"";width:.4rem;height:.4rem;background:var(--site-accent);flex:0 0 auto}
.site-pipeline{display:grid;grid-template-columns:minmax(0,1fr) auto minmax(0,1fr) auto minmax(0,1fr);
gap:.75rem;align-items:stretch;margin:0 0 1.75rem}
.site-pipeline-node{min-width:0;padding:1rem 1.05rem;background:var(--site-surface);border:1px solid var(--site-border)}
.site-pipeline-index{display:block;font-family:var(--site-mono);font-size:.68rem;font-weight:700;
letter-spacing:.16em;color:var(--site-accent)}
.site-pipeline-node h3{margin:.35rem 0 .35rem;font-size:.98rem}
.site-pipeline-node p{margin:0;color:var(--site-muted);font-size:.9rem}
.site-pipeline-arrow{display:flex;align-items:center;justify-content:center;color:var(--site-accent)}
.site-sprite{display:inline-block;width:24px;height:24px;vertical-align:-6px;fill:currentColor}
.site-summary{margin:.2rem 0 0;max-width:var(--site-measure);font-size:1.02rem}
.site-freshness{margin:.55rem 0 1.25rem;color:var(--site-muted);font-size:.85rem}
.site-cards{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:.9rem;margin:0 0 1.75rem}
.site-card-link{display:block;padding:1.05rem 1.1rem;background:var(--site-surface);border:1px solid var(--site-border);
text-decoration:none;color:inherit;overflow-wrap:anywhere}
.site-card-link:hover{border-color:var(--site-accent)}
.site-card-link h3{display:flex;align-items:baseline;justify-content:space-between;gap:.5rem;margin:0 0 .35rem;font-size:.98rem}
.site-card-link h3::after{content:"▸";color:var(--site-accent)}
.site-card-link p{margin:0;color:var(--site-muted);font-size:.9rem}
.site-card{min-width:0;background:var(--site-surface);border:1px solid var(--site-border);
padding:clamp(1.1rem,3vw,1.75rem);margin-bottom:1.5rem;overflow-wrap:anywhere}
.site-card h1{margin:0 0 .4rem;font-size:clamp(1.5rem,4vw,2.1rem)}
.site-card h2{margin:0 0 .8rem;font-size:1.14rem}
.site-subtitle{margin:0 0 1rem;color:var(--site-muted);font-size:1rem}
.site-note{color:var(--site-muted)}
.site-prose p{margin:0 0 1rem;max-width:var(--site-measure)}
.site-prose p:last-child{margin-bottom:0}
.site-transparency h2{margin:0 0 .5rem}
.site-transparency .site-facts{margin:.85rem 0 1.1rem}
.site-actions{display:flex;flex-wrap:wrap;gap:.6rem;margin:1.25rem 0 0}
.site-header .site-actions{margin:0}
.site-button{display:inline-flex;align-items:center;justify-content:center;min-height:44px;max-width:100%;
padding:.6rem 1.05rem;border:1px solid var(--site-border-strong);background:transparent;color:var(--site-text);
font-family:var(--site-mono);font-size:.86rem;font-weight:700;text-decoration:none;text-align:center;overflow-wrap:anywhere}
.site-button:hover{border-color:var(--site-accent);color:var(--site-accent)}
.site-button.alt{background:var(--site-accent);color:var(--site-accent-text);border-color:var(--site-accent);box-shadow:var(--site-shadow)}
.site-button.alt:hover{background:var(--site-primary);color:var(--site-primary-text);border-color:var(--site-primary)}
.site-metrics{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,10.5rem),1fr));gap:.75rem;margin:0 0 1.25rem}
.site-metric{min-width:0;padding:.85rem .95rem;background:var(--site-surface-2);border:1px solid var(--site-border);
border-top:2px solid var(--site-accent)}
.site-metric dt{color:var(--site-muted);font-size:.74rem;font-family:var(--site-mono);letter-spacing:.06em;text-transform:uppercase}
.site-metric dd{margin:.35rem 0 0;font-size:1.45rem;font-weight:700;font-variant-numeric:tabular-nums;
font-family:var(--site-mono);letter-spacing:-.02em}
.site-table-wrap{width:100%;max-width:100%;min-width:0;overflow-x:auto;overscroll-behavior-x:contain;
-webkit-overflow-scrolling:touch;margin:.75rem 0 1rem;border:1px solid var(--site-border);background:var(--site-surface)}
.site-table-wrap table{width:100%;min-width:38rem;border-collapse:collapse;background:transparent;font-variant-numeric:tabular-nums}
.site-facts table{min-width:0}
.site-facts th{text-transform:none;font-size:.88rem;color:var(--site-text);font-weight:600;font-family:var(--site-font);letter-spacing:0}
.site-table-wrap th,.site-table-wrap td{padding:.6rem .75rem;border-bottom:1px solid var(--site-border);text-align:left;
vertical-align:top;overflow-wrap:anywhere}
.site-table-wrap th{background:var(--site-surface-2);color:var(--site-muted);font-family:var(--site-mono);
font-size:.7rem;font-weight:700;letter-spacing:.1em;text-transform:uppercase}
.site-table-wrap tbody tr:last-child td{border-bottom:0}
.site-table-wrap tbody tr:hover{background:var(--site-surface-2)}
.site-plans{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,17rem),1fr));gap:1rem;margin:1.5rem 0 2rem}
.site-plan{display:flex;flex-direction:column;gap:.7rem;min-width:0;padding:1.1rem 1.15rem;background:var(--site-surface);border:1px solid var(--site-border)}
.site-plan h2{margin:0;font-size:1.1rem}
.site-plan-price{display:flex;flex-wrap:wrap;align-items:baseline;gap:.35rem;margin:0;font-family:var(--site-mono);color:var(--site-text)}
.site-plan-amount{font-size:1.9rem;font-weight:700;line-height:1;font-variant-numeric:tabular-nums;letter-spacing:-.02em}
.site-plan-currency,.site-plan-interval{font-size:.76rem;color:var(--site-muted);letter-spacing:.06em;text-transform:uppercase}
.site-plan-copy{margin:0;color:var(--site-muted)}
.site-plan-limits{display:grid;gap:.4rem;margin:0;padding:0;list-style:none}
.site-plan-limits li{position:relative;padding-left:.85rem;color:var(--site-muted)}
.site-plan-limits li::before{content:"";position:absolute;left:0;top:.62em;width:.35rem;height:1px;background:var(--site-accent)}
.site-plan .site-button{margin-top:auto}
.site-rates{margin-top:2rem}
.site-rate-bound{font-family:var(--site-mono);font-size:.66rem;letter-spacing:.08em;text-transform:uppercase;color:var(--site-accent)}
.site-main form p{margin:.9rem 0}
.site-main label{font-weight:600}
.site-main input{width:100%;max-width:30rem;min-height:44px;padding:.55rem .65rem;border:1px solid var(--site-border-strong);
background:var(--site-surface);color:var(--site-text);font:inherit}
.site-main button{min-height:44px;padding:.6rem 1.05rem;border:1px solid var(--site-accent);
background:var(--site-accent);color:var(--site-accent-text);font:inherit;font-weight:700;cursor:pointer}
.site-main .status{padding:.7rem .85rem;border-left:var(--site-step) solid var(--site-accent);background:var(--site-surface-2)}
.site-links{display:flex;gap:1rem;flex-wrap:wrap;margin-top:1.5rem;font-size:.9rem}
.site-footer{margin-top:2.5rem;padding:1.5rem 0 2rem;border-top:1px solid var(--site-border);
display:grid;grid-template-columns:minmax(0,1.5fr) repeat(3,minmax(0,1fr));gap:1.5rem;font-size:.86rem;color:var(--site-muted)}
.site-footer-brand{display:block;font-family:var(--site-mono);font-weight:700;color:var(--site-text)}
.site-footer-tagline{display:block;margin-top:.3rem}
.site-footer-col{display:flex;flex-direction:column;gap:.35rem;min-width:0}
.site-footer-heading{margin:0 0 .15rem;font-family:var(--site-mono);font-size:.68rem;letter-spacing:.14em;
text-transform:uppercase;color:var(--site-text)}
.site-footer-links{display:flex;flex-direction:column;gap:.35rem}
.site-footer a{color:var(--site-muted);text-decoration:none}
.site-footer a:hover{color:var(--site-accent)}
.site-docs{display:grid;grid-template-columns:minmax(0,15rem) minmax(0,1fr);gap:1.5rem;align-items:start}
.site-docs-nav{padding:.9rem 1rem;background:var(--site-surface);border:1px solid var(--site-border)}
.site-docs-nav-title{margin:0 0 .55rem;color:var(--site-muted);font-size:.68rem;font-family:var(--site-mono);font-weight:700;
letter-spacing:.14em;text-transform:uppercase}
.site-docs-nav ul{margin:0;padding:0;list-style:none;display:flex;flex-direction:column;gap:.1rem}
.site-docs-nav a{display:block;padding:.45rem .55rem;color:var(--site-text);font-size:.92rem;text-decoration:none;
border-left:var(--site-pixel) solid transparent}
.site-docs-nav a:hover{background:var(--site-surface-2)}
.site-docs-nav a[aria-current=page]{background:var(--site-surface-2);border-left-color:var(--site-accent);font-weight:700}
.site-docs-body{min-width:0}
.site-doc-section{margin:0 0 1.6rem}
.site-doc-section h2{margin:0 0 .55rem;font-size:1.1rem}
.site-doc-section p{margin:0 0 .8rem;max-width:var(--site-measure)}
.site-list{margin:0 0 .8rem;padding-left:1.15rem}
.site-list li{margin:.2rem 0}
.site-code{margin:0 0 .9rem;padding:.9rem 1rem;background:var(--site-surface-2);
border:1px solid var(--site-border);border-left:var(--site-step) solid var(--site-accent);
overflow-x:auto;font-family:var(--site-mono);font-size:.84rem;line-height:1.55;white-space:pre}
.site-code code{font:inherit}
.site-chart{display:block;width:100%;height:auto;margin:0 0 .8rem;overflow:visible}
.site-chart-grid line{stroke:var(--site-border);stroke-width:1}
.site-chart-grid text,.site-chart-axis text{fill:var(--site-muted);font-family:var(--site-mono);font-size:12px;
font-variant-numeric:tabular-nums}
.site-chart-axis text{text-anchor:middle}
.site-chart-seg-0{fill:var(--chart-1)}
.site-chart-seg-1{fill:var(--chart-2)}
.site-chart-seg-2{fill:var(--chart-3)}
.site-chart-seg-3{fill:var(--chart-4)}
.site-chart-seg-4{fill:var(--chart-5)}
.site-chart-other{fill:var(--chart-6)}
.site-legend{display:flex;flex-wrap:wrap;gap:.3rem 1.1rem;margin:0;padding:0;list-style:none;font-size:.85rem;color:var(--site-muted)}
.site-legend li{display:flex;align-items:center;gap:.4rem;min-width:0;overflow-wrap:anywhere}
.site-swatch{width:.7rem;height:.7rem;flex:0 0 auto}
.site-swatch-0{background:var(--chart-1)}
.site-swatch-1{background:var(--chart-2)}
.site-swatch-2{background:var(--chart-3)}
.site-swatch-3{background:var(--chart-4)}
.site-swatch-4{background:var(--chart-5)}
.site-swatch-other{background:var(--chart-6)}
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
 .site-docs-nav a{border-left:0;padding:.35rem .5rem}
 .site-spec-item{border-left:0;padding-left:0}
 .site-spec-item+.site-spec-item{border-top:1px solid var(--site-border);padding-top:.7rem;margin-top:.4rem}
}
@media(max-width:40rem){
 .site-cards{grid-template-columns:1fr}
 .site-footer{grid-template-columns:1fr}
 .site-footer-links a,.site-docs-nav a{display:flex;align-items:center;min-height:44px}
 .site-skip{display:flex;align-items:center;min-height:44px}
 .site-brand{display:flex;align-items:center;min-height:44px}
 .site-doc-facts{max-width:100%;overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
 .site-doc-facts table{min-width:min-content}
 .site-doc-facts th,.site-doc-facts td{overflow-wrap:normal;word-break:normal}
 .site-chart-wrap{max-width:100%;overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch}
 .site-chart{min-width:960px}
 .site-nav:after{content:"";position:sticky;right:0;z-index:1;flex:0 0 2.5rem;margin-left:-2.5rem;
 background:linear-gradient(90deg,transparent,var(--site-surface));pointer-events:none}
 .site-nav a:focus-visible{scroll-margin-inline-end:2.5rem}
 .site-band{padding:1.5rem 1rem}
 .site-hero{padding:1.25rem 1rem}
}
@media(max-width:26rem){
 .site-metrics{grid-template-columns:1fr}
 .site-actions{gap:.5rem}
 .site-card{padding:.9rem}
}
@media (prefers-reduced-motion: no-preference){
@keyframes site-marquee{from{transform:translateX(0)}to{transform:translateX(-50%)}}
@keyframes site-blink{0%,49%{opacity:1}50%,100%{opacity:0}}
@keyframes site-flow{from{transform:translateX(0)}to{transform:translateX(6px)}}
.site-ticker-track{animation:site-marquee 60s steps(60,end) infinite}
.site-terminal-caret{animation:site-blink 1.1s steps(1,end) infinite}
.site-pipeline-arrow .site-sprite{animation:site-flow 1.5s steps(4,end) infinite}
.site-pipeline-arrow:nth-child(4) .site-sprite{animation-delay:.35s}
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
    let mut encoded = String::with_capacity(8);
    for byte in bytes.iter().take(4) {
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
    short_digest(&hasher.finalize())
}
