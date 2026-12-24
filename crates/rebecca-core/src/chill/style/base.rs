//! The look every app starts with. It sits in a cascade layer, so anything an app says wins over
//! it, and it reads its colors and sizes from the theme's variables.

pub const BASE: &str = r#"
@layer base{
:root{--on-page:var(--ink);--on-page-muted:var(--muted);--on-page-line:var(--line);--on-page-accent:var(--accent-text);--field-bg:var(--card);
--r:var(--radius,14px);--b:var(--border,1px);--s:var(--space,1);--soft:color-mix(in srgb,var(--accent) 13%,transparent);
--lift:var(--shadow,0 1px 2px rgba(0,0,0,.04),0 10px 24px -18px rgba(0,0,0,.22))}
*{box-sizing:border-box}
html{-webkit-text-size-adjust:100%;font-size:var(--text-size,16px)}
body{margin:0;font:1rem/1.6 var(--font,ui-sans-serif,system-ui,-apple-system,"Segoe UI",Roboto,sans-serif);color:var(--ink);background:var(--bg);min-height:100vh;display:flex;flex-direction:column}
.wrap{width:100%;max-width:var(--width,1040px);margin:0 auto;padding:0 20px}main.wrap{padding-top:calc(28px*var(--s));padding-bottom:calc(48px*var(--s));flex:1}
::selection{background:var(--accent);color:var(--on-accent)}
:focus-visible{outline:3px solid color-mix(in srgb,var(--accent) 45%,transparent);outline-offset:2px}
a{color:var(--accent-text);text-underline-offset:.18em}
h1,h2{font-family:var(--heading-font,inherit);text-wrap:balance}
h1{font-size:2.1rem;line-height:1.15;letter-spacing:-.02em;margin:.2em 0 .5em}h2{font-size:1.35rem;line-height:1.3;letter-spacing:-.01em;margin:1.4em 0 .6em}
p{margin:.4em 0 .9em;text-wrap:pretty}.muted{color:var(--muted)}.small{font-size:.875rem}.lead{font-size:1.15rem;color:var(--muted);max-width:42em}
nav.top{background:color-mix(in srgb,var(--card) 88%,transparent);-webkit-backdrop-filter:blur(12px);backdrop-filter:blur(12px);border-bottom:var(--b) solid var(--line);position:sticky;top:0;z-index:5}
nav.top .wrap{display:flex;align-items:center;justify-content:space-between;gap:14px;min-height:60px;flex-wrap:wrap;padding-top:8px;padding-bottom:8px}
.brand{font-family:var(--heading-font,inherit);font-weight:800;font-size:1.1rem;color:var(--ink);text-decoration:none;letter-spacing:-.01em}
.links{display:flex;align-items:center;gap:16px;flex-wrap:wrap}.links a:not(.btn){color:var(--ink);text-decoration:none;font-weight:500}.links a:not(.btn):hover{color:var(--accent-text)}
.links form{margin:0}.who{color:var(--muted);font-size:.9rem}
.linkish{background:none;border:0;padding:0;font:inherit;font-weight:500;color:var(--ink);cursor:pointer}
.btn{display:inline-flex;align-items:center;justify-content:center;gap:6px;background:var(--accent);color:var(--on-accent);border:max(1px,var(--b)) solid var(--accent);border-radius:min(var(--r),10px);padding:.6em 1.15em;font:inherit;font-weight:600;line-height:1.5;text-decoration:none;cursor:pointer;touch-action:manipulation;transition:filter .15s,translate .15s,background-color .15s,border-color .15s,box-shadow .15s}
.btn:hover{filter:brightness(1.08);translate:0 -1px}.btn:active{translate:0 0}.btn:disabled{opacity:.5;cursor:not-allowed}
.btn.small{padding:.35em .8em;font-size:.9rem}.btn.big{padding:.8em 1.6em;font-size:1.1rem}
.btn.ghost{background:transparent;color:var(--accent-text);border-color:color-mix(in srgb,var(--accent-text) 40%,transparent)}.btn.ghost:hover{background:color-mix(in srgb,var(--accent-text) 9%,transparent);filter:none}
.btn.soft{background:var(--soft);color:var(--accent-text);border-color:transparent}
.btn.danger{background:var(--danger);border-color:var(--danger);color:var(--on-danger)}
.card,.stat,.table-wrap,.details,.popup,.hero{color:var(--on-page);--ink:var(--on-page);--muted:var(--on-page-muted);--line:var(--on-page-line);--accent-text:var(--on-page-accent)}
.card{background:var(--card);border:var(--b) solid var(--line);border-radius:var(--r);padding:calc(22px*var(--s));box-shadow:var(--lift);min-width:0}
.card>:first-child,.box>:first-child,.details>:nth-child(2),.popup>:first-child{margin-top:0}.card>:last-child,.box>:last-child,.details>:last-child,.popup>:last-child{margin-bottom:0}
.card h1,.card h2{font-size:1.2rem;margin:.1em 0 .4em}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,240px),1fr));gap:calc(18px*var(--s));margin:16px 0}
.columns{display:grid;grid-template-columns:repeat(var(--n,2),minmax(0,1fr));gap:calc(24px*var(--s));margin:16px 0}
.row{display:flex;flex-wrap:wrap;align-items:center;gap:calc(10px*var(--s));margin:12px 0}.row>h1,.row>h2{margin:0;flex:1;min-width:140px}.row>p{margin:0}.row>.form{display:inline-flex;margin:0;max-width:none;gap:0}
.inline-link{margin-left:.35em}.live{display:contents}.stack{display:grid;grid-template-columns:minmax(0,1fr);align-content:start;gap:calc(14px*var(--s));margin:12px 0}.stack>:is(h1,h2,p,.row,.form){margin-top:0;margin-bottom:0}.columns>.stack{margin:0}
.form.bare{display:inline-flex;margin:0;gap:0;max-width:none}.narrow{max-width:440px;margin:24px auto}.box{padding:calc(16px*var(--s));border-radius:var(--r);background:var(--soft)}.spacer{height:calc(24px*var(--s))}hr{border:0;border-top:max(1px,var(--b)) solid var(--line);margin:28px 0}
.section{margin:calc(28px*var(--s)) 0}
.hero{padding:calc(28px*var(--s)) 28px;margin-bottom:18px;border-radius:calc(var(--r)*1.3);background:radial-gradient(circle at top right,color-mix(in srgb,var(--accent) 18%,transparent),transparent 58%),var(--card);border:var(--b) solid var(--line)}
.hero h1{font-size:clamp(1.85rem,4.5vw,2.6rem);margin:.15em 0 .25em}
.list{padding-left:1.2em}.list li{margin:.3em 0}
.badge{display:inline-block;font-size:.78rem;font-weight:600;padding:.2em .75em;border-radius:99px;background:var(--accent-soft);color:var(--accent-ink)}
.badge.success,.alert.success{background:var(--success-soft);color:var(--success-ink)}.badge.danger,.alert.danger{background:var(--danger-soft);color:var(--danger-ink)}.badge.warning,.alert.warning{background:var(--warning-soft);color:var(--warning-ink)}
.badge+.badge{margin-left:6px}.row>.badge{margin-left:0}.badge.solid{background:var(--accent);color:var(--on-accent)}
.alert{padding:12px 16px;border-radius:min(var(--r),12px);margin:0 0 18px;background:var(--accent-soft);color:var(--accent-ink);border:max(1px,var(--b)) solid color-mix(in srgb,currentcolor 25%,transparent)}
.empty{text-align:center;padding:calc(40px*var(--s)) 20px;border:2px dashed var(--line);border-radius:var(--r);color:var(--muted)}
.stat{display:flex;flex-direction:column;padding:calc(18px*var(--s));background:var(--card);border:var(--b) solid var(--line);border-radius:var(--r)}
.stat-value{font-size:clamp(1.6rem,4vw,2.1rem);font-weight:800;letter-spacing:-.02em;font-variant-numeric:tabular-nums}.stat-label{color:var(--muted);font-size:.9rem}
.progress-wrap{display:grid;gap:8px;margin:14px 0}.progress-label{display:flex;justify-content:space-between;gap:12px;font-size:.9rem;font-weight:600;font-variant-numeric:tabular-nums}
.progress-track{height:12px;border-radius:999px;background:var(--soft);overflow:hidden;border:1px solid color-mix(in srgb,var(--accent) 20%,transparent)}
.progress-fill{height:100%;border-radius:999px;background:linear-gradient(90deg,var(--accent),color-mix(in srgb,var(--accent) 62%,#ec4899));transition:width .25s ease}
.avatar{display:inline-grid;place-items:center;flex:none;width:36px;height:36px;border-radius:50%;background:var(--accent);color:var(--on-accent);font-weight:700;font-size:.85rem}
.avatar.big{width:64px;height:64px;font-size:1.4rem}.avatar.small{width:26px;height:26px;font-size:.65rem}
img{max-width:100%;border-radius:min(var(--r),12px)}pre{background:#16151c;color:#ecebf2;padding:14px 16px;border-radius:min(var(--r),12px);overflow:auto;font-size:.9rem}
code{font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;font-size:.9em}
blockquote{margin:16px 0;padding:6px 18px;border-left:4px solid var(--accent);color:var(--muted)}
.table-wrap{overflow-x:auto;border:var(--b) solid var(--line);border-radius:var(--r);background:var(--card)}table{border-collapse:collapse;width:100%}
th,td{text-align:left;padding:10px 14px;border-bottom:1px solid var(--line)}th{font-size:.85rem;color:var(--muted);font-weight:600}tr:last-child td{border-bottom:0}
.form{display:grid;gap:calc(14px*var(--s));max-width:560px;margin:12px 0}.field{display:grid;gap:6px;font-weight:600;font-size:.95rem}
.field input,.field textarea,.field select{font:inherit;font-weight:400;width:100%;padding:.65em .8em;border:max(1px,var(--b)) solid var(--on-page-line);border-radius:min(var(--r),10px);background:var(--field-bg);color:var(--on-page);transition:border-color .15s,box-shadow .15s}
.field input:focus,.field textarea:focus,.field select:focus{outline:0;box-shadow:0 0 0 3px var(--soft);border-color:var(--accent)}
.field input[type=checkbox]{width:20px;height:20px;justify-self:start;accent-color:var(--accent)}.field:has(>input[type=checkbox]){display:flex;flex-flow:row-reverse wrap;justify-content:flex-end;align-items:center;gap:4px 10px}.field.invalid input,.field.invalid textarea{border-color:var(--danger)}
.error{color:var(--danger-ink);font-weight:500}.form .btn{justify-self:start}
.details{background:var(--card);border:var(--b) solid var(--line);border-radius:min(var(--r),14px);padding:0 calc(18px*var(--s))}.details+.details{margin-top:10px}
.details summary{cursor:pointer;font-weight:600;padding:calc(14px*var(--s)) 0;list-style:none;display:flex;justify-content:space-between;gap:12px}.details summary::-webkit-details-marker{display:none}
.details summary::after{content:"+";color:var(--muted);font-weight:400;font-size:1.3em;line-height:1.2}.details[open] summary::after{content:"\2212"}.details[open]{padding-bottom:calc(16px*var(--s))}
.popup{margin:auto;text-align:start;width:min(92vw,480px);background:var(--card);border:var(--b) solid var(--line);border-radius:var(--r);padding:calc(26px*var(--s));box-shadow:0 30px 80px -20px rgba(0,0,0,.45);opacity:0;scale:.96;transition:opacity .18s,scale .18s,overlay .18s allow-discrete,display .18s allow-discrete}
.popup:popover-open{opacity:1;scale:1}@starting-style{.popup:popover-open{opacity:0;scale:.96}}.popup::backdrop{background:rgba(10,10,16,.5);backdrop-filter:blur(2px)}
.chart{--mark:var(--accent-text);margin:16px 0;font-size:.85rem;line-height:1.4;container-type:inline-size}.card>.chart:only-child,.columns>.chart,.grid>.chart{margin:0}
.chart figcaption{font-size:1rem;font-weight:600;margin-bottom:12px}
.chart .legend{display:flex;flex-wrap:wrap;gap:4px 16px;list-style:none;margin:0 0 12px;padding:0}.legend li{display:flex;align-items:center;gap:7px}.legend i{width:11px;height:11px;border-radius:3px;background:var(--mark)}.legend i.line{width:16px;height:3px}
.plot{display:grid;grid-template-columns:auto minmax(0,1fr) auto;grid-template-rows:200px auto;padding-top:22px;color:var(--muted)}
.scale{grid-column:1;margin-right:10px;display:flex;flex-direction:column;justify-content:space-between;text-align:right;font-variant-numeric:tabular-nums}.scale span{height:0;line-height:0}
.plot .area{grid-column:2;position:relative}.area hr{position:absolute;inset-inline:0;margin:0;border:0;border-top:1px solid var(--line)}.area .zero{border-color:color-mix(in srgb,var(--muted) 55%,transparent)}
.area svg{position:absolute;inset:0;width:100%;height:100%;overflow:visible}.area polyline{fill:none;stroke:var(--mark);stroke-width:2;stroke-linejoin:round;stroke-linecap:round;vector-effect:non-scaling-stroke}.area polygon{fill:var(--mark);opacity:.1}
.slot{position:absolute;inset-block:0;display:flex;justify-content:center;align-items:flex-end;gap:2px;padding-inline:min(12%,6px)}
.slot>i{position:relative;flex:1;max-width:24px;border-radius:4px 4px 0 0;background:var(--mark)}.slot>i.below{border-radius:0 0 4px 4px}.slot:hover>i:not(.dot){filter:brightness(1.12)}
.slot>i b{position:absolute;bottom:100%;left:50%;translate:-50% -3px;font-style:normal;font-weight:600;color:var(--ink);white-space:nowrap}.slot>i.below b{bottom:auto;top:100%;translate:-50% 3px}
.slot>i.dot{position:absolute;left:var(--at);width:12px;height:12px;border-radius:50%;border:2px solid var(--card);translate:-50% 50%;opacity:0}.slot:hover>i.dot,.slot>i.shown,.slot:nth-last-child(1)>i.dot{opacity:1}
.slot:has(.dot):hover::before{content:"";position:absolute;inset-block:0;left:var(--at);border-left:1px solid var(--muted)}
.tip{position:absolute;bottom:calc(100% - 12px);left:var(--at);translate:-50% 0;z-index:2;display:grid;gap:2px;padding:8px 12px;border-radius:8px;background:var(--card);color:var(--ink);border:1px solid var(--line);box-shadow:0 8px 24px -8px rgba(0,0,0,.3);white-space:nowrap;pointer-events:none;opacity:0;transition:opacity .12s}.slot:hover .tip{opacity:1}.slot.near .tip{translate:-20px 0}.slot.far .tip{translate:calc(20px - 100%) 0}
.tip small,.tip span{color:var(--muted)}.tip b{color:var(--ink);font-size:.95rem}.tip i{display:inline-block;width:12px;height:3px;border-radius:2px;background:var(--mark);vertical-align:middle;margin-right:7px}
.ends{grid-column:3;margin-left:10px;position:relative;color:var(--ink);font-weight:600}.ends span{position:absolute;left:0;translate:0 50%;white-space:nowrap}
.names{grid-column:2;position:relative;height:1.5em;margin-top:8px}.names span{position:absolute;translate:-50% 0;white-space:nowrap}.on-narrow{display:none}
@container (max-width:480px){.on-wide{display:none}.on-narrow{display:inline}.legend~.plot .ends{display:none}.plot{grid-template-rows:170px auto}}
.lying{display:grid;grid-template-columns:fit-content(40%) minmax(0,1fr);gap:10px 14px;align-items:center}.lying>span{text-align:right;overflow-wrap:anywhere}.lying>div{display:grid;gap:2px;border-left:1px solid color-mix(in srgb,var(--muted) 55%,transparent)}
.lying div div{display:flex;align-items:center;gap:8px}.lying i{height:16px;width:calc((100% - var(--room))*var(--v));min-width:2px;border-radius:0 4px 4px 0;background:var(--mark)}.lying b{font-weight:600;white-space:nowrap}
.numbers{margin-top:12px;color:var(--muted)}.numbers summary{cursor:pointer;width:fit-content}.numbers table{margin-top:8px;color:var(--ink);font-variant-numeric:tabular-nums}.numbers :is(th,td){padding:5px 10px}.numbers :is(th,td):not(:first-child){text-align:right}
.unseen{position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap}
@media print{.chart i,.chart svg{print-color-adjust:exact}}@media (forced-colors:active){.chart i,.chart svg{forced-color-adjust:none}}
.markdown>:first-child{margin-top:0}.markdown>:last-child{margin-bottom:0}.markdown h3{font-size:1.12rem;margin:1.2em 0 .5em}.markdown h4{font-size:1rem;margin:1.1em 0 .4em}.markdown .table-wrap{margin:14px 0}.markdown :not(pre)>code{background:var(--soft);padding:.15em .4em;border-radius:5px}.markdown li>p{margin:.3em 0}.markdown a{overflow-wrap:anywhere}
.debug{margin:18px 0;border:1px dashed var(--warning);border-radius:12px;background:var(--warning-soft);color:var(--warning-ink)}.debug summary{padding:8px 14px;cursor:pointer;font-weight:600}.debug pre{margin:0;border-radius:0 0 12px 12px}
footer.wrap{padding:24px 20px 40px;border-top:var(--b) solid var(--line)}
.center{text-align:center;justify-content:center;justify-items:center;align-items:center}.center .lead,.center>img,.center>.form{margin-inline:auto}.hero.center .row{justify-content:center}
.between{justify-content:space-between}.end{justify-content:flex-end}.full{width:100%;max-width:none}.tight{gap:6px}.roomy{gap:36px}
.wide{width:min(94vw,1400px);max-width:none;margin-inline:calc(50% - min(47vw,700px))}
.card.soft,.section.soft{background:var(--accent-soft);border-color:transparent;box-shadow:none}
.card.solid,.hero.solid,.box.solid{background:var(--accent);color:var(--on-accent);--ink:var(--on-accent);--muted:color-mix(in srgb,var(--on-accent) 82%,var(--accent));--line:color-mix(in srgb,var(--on-accent) 25%,transparent);--accent-text:var(--on-accent);border-color:transparent}
.card.glass,.box.glass,.hero.glass{background:color-mix(in srgb,var(--card) 60%,transparent);-webkit-backdrop-filter:blur(16px) saturate(1.5);backdrop-filter:blur(16px) saturate(1.5)}
.card.plain,.hero.plain,.stat.plain,.box.plain{background:none;border-color:transparent;box-shadow:none;padding-inline:0}
.hero.big{padding-block:calc(72px*var(--s))}.hero.big h1{font-size:clamp(2.4rem,7vw,4.2rem);letter-spacing:-.035em;line-height:1.05}
.text.big{font-size:1.2rem}.text.small{font-size:.875rem}
@media (max-width:640px){
.wrap{padding:0 14px}main.wrap{padding-top:18px;padding-bottom:36px}
nav.top .wrap{gap:10px;min-height:54px}.links{gap:12px;font-size:.95rem}
.hero{padding:28px 20px}.hero.big{padding-block:44px}.card{padding:calc(18px*var(--s))}
.btn{min-height:44px;padding:.55em 1em}.row{gap:8px}.grid{gap:12px}.columns{grid-template-columns:minmax(0,1fr)}
.stat{padding:14px}th,td{padding:8px 10px;font-size:.92rem}
}
@media (prefers-reduced-motion:reduce){*,::before,::after{animation-duration:.01ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important}}
}
@keyframes rb-fade_in{from{opacity:0}}
@keyframes rb-slide_up{from{opacity:0;translate:0 28px}}
@keyframes rb-slide_down{from{opacity:0;translate:0 -28px}}
@keyframes rb-slide_left{from{opacity:0;translate:36px 0}}
@keyframes rb-slide_right{from{opacity:0;translate:-36px 0}}
@keyframes rb-pop{0%{opacity:0;scale:.85}70%{scale:1.04}}
@keyframes rb-shake{20%,60%{translate:-6px 0}40%,80%{translate:6px 0}}
@keyframes rb-pulse{50%{opacity:.55}}
@keyframes rb-float{50%{translate:0 -10px}}
@keyframes rb-bounce{0%,100%{translate:0 0;animation-timing-function:cubic-bezier(0,0,.2,1)}50%{translate:0 -14px;animation-timing-function:cubic-bezier(.8,0,1,1)}}
@keyframes rb-wiggle{25%{rotate:-3deg}75%{rotate:3deg}}
@keyframes rb-spin{to{rotate:360deg}}
@keyframes rb-shine{50%{filter:brightness(1.25)}}
"#;
