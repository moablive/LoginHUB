//! As seções da página, na ordem do Vue: Hero, Trust, Problem, HighlightRows, Features, Showcase, HowItWorks, Security,
//! Pricing, Faq, FinalCta e Footer. Os textos vêm do dicionário (`i18n`); as "telas" são desenhadas em HTML/SVG (nenhum dado real do cofre).

use crate::checkout::{ir_para_formulario, CheckoutForm};
use crate::i18n::{d, lista, t, textos, tt, txt};
use crate::icones::Icone;
use crate::links::{ARTIST_URL, CONTACT_URL, LABEL_URL, LOGINHUB_URL, LOGIN_URL, PRIVACY_URL, TERMS_URL};
use leptos::prelude::*;

#[component]
fn SectionHeading(kicker: &'static str, title: &'static str, #[prop(optional)] lead: Option<&'static str>, #[prop(optional)] center: bool) -> impl IntoView {
    view! {
        <div class=if center { "max-w-3xl mx-auto text-center" } else { "max-w-3xl " }>
            <span class="aw-kicker">
                <span class="h-px w-6 bg-accent/70" aria-hidden="true"></span>
                {tt(kicker)}
            </span>
            <h2 class="aw-title mt-4">{tt(title)}</h2>
            {lead.map(|l| view! { <p class=if center { "aw-lead mt-5 mx-auto" } else { "aw-lead mt-5 " }>{tt(l)}</p> })}
        </div>
    }
}

#[component]
pub fn Hero() -> impl IntoView {
    view! {
        <section id="topo" class="relative overflow-hidden pt-32 pb-20 md:pt-40 md:pb-28">
            <div class="absolute inset-0 aw-glow" aria-hidden="true"></div>
            <div class="absolute inset-0 aw-grid-bg opacity-70" aria-hidden="true"></div>

            <div class="aw-container relative grid items-center gap-14 lg:grid-cols-[1.05fr_0.95fr]">
                <div>
                    <span class="inline-flex items-center gap-2 rounded-full border border-accent/30 bg-accent/10 px-3.5 py-1.5 text-xs font-semibold text-accent">
                        <Icone nome="shield-check" class="h-3.5 w-3.5" />
                        {tt("hero.badge")}
                    </span>

                    <h1 class="mt-6 text-[clamp(2.4rem,1.4rem+3.6vw,4rem)] font-extrabold leading-[1.05] tracking-tight">
                        <span class="aw-text-gradient">{tt("hero.title")}</span>
                    </h1>

                    <p class="aw-lead mt-6 text-[1.1rem]">{tt("hero.subtitle")}</p>

                    <div class="mt-9 flex flex-wrap gap-3">
                        <button class="aw-btn aw-btn-primary" on:click=move |_| ir_para_formulario()>
                            {tt("hero.ctaPrimary")}
                            <Icone nome="arrow-right" class="h-4 w-4" />
                        </button>
                        <a href=LOGIN_URL class="aw-btn aw-btn-ghost">
                            <Icone nome="log-in" class="h-4 w-4" />
                            {tt("hero.ctaLogin")}
                        </a>
                    </div>

                    <dl class="mt-12 grid max-w-lg grid-cols-3 gap-6 border-t border-border-soft pt-7">
                        {move || lista(d("hero.stats")).into_iter().map(|s| view! {
                            <div>
                                <dt class="text-xl font-bold tracking-tight md:text-2xl">{txt(s, "value")}</dt>
                                <dd class="mt-1 text-xs leading-snug text-muted">{txt(s, "label")}</dd>
                            </div>
                        }).collect_view()}
                    </dl>
                </div>

                <VaultVisual />
            </div>
        </section>
    }
}

/// Ilustração abstrata: cofre + onda. Tudo SVG/CSS, nenhuma imagem para baixar (é o maior elemento acima da dobra).
#[component]
fn VaultVisual() -> impl IntoView {
    const ICONES: [&str; 4] = ["key-round", "key-round", "key-round", "file-lock-2"];
    view! {
        <div class="relative aw-float" aria-hidden="true">
            <div class="absolute -inset-6 rounded-[2rem] bg-gradient-to-br from-accent/25 to-accent-2/10 blur-2xl"></div>

            <div class="relative rounded-xl2 border border-border-soft bg-surface/90 p-5 shadow-2xl backdrop-blur">
                <div class="flex items-center justify-between border-b border-border-soft pb-4">
                    <div class="flex items-center gap-2.5">
                        <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="lock" class="h-4 w-4" /></span>
                        <div>
                            <p class="text-sm font-semibold">{tt("hero.vault.label")}</p>
                            <p class="text-[0.7rem] uppercase tracking-widest text-muted">{tt("hero.vault.status")}</p>
                        </div>
                    </div>
                    <div class="flex gap-1.5">
                        <span class="h-2 w-2 rounded-full bg-accent/70"></span>
                        <span class="h-2 w-2 rounded-full bg-accent-2/60"></span>
                        <span class="h-2 w-2 rounded-full bg-muted/40"></span>
                    </div>
                </div>

                <ul class="mt-4 space-y-2.5">
                    {move || textos(d("hero.vault.entries")).into_iter().enumerate().map(|(i, entrada)| view! {
                        <li class="flex items-center justify-between rounded-lg border border-border-soft bg-surface-2/70 px-3.5 py-3">
                            <span class="flex items-center gap-2.5 text-sm font-medium">
                                <Icone nome=ICONES[i.min(3)] class="h-4 w-4 text-accent" />
                                {entrada}
                            </span>
                            <span class="font-mono text-xs tracking-[0.2em] text-muted">"••••••••"</span>
                        </li>
                    }).collect_view()}
                </ul>

                <div class="mt-5 flex items-center gap-3 rounded-lg bg-gradient-to-r from-accent/12 to-transparent px-3.5 py-3">
                    <Icone nome="shield-check" class="h-4 w-4 shrink-0 text-accent" />
                    <svg viewBox="0 0 240 24" class="h-6 w-full text-accent/70" fill="none">
                        <path d="M0 12 Q 15 2 30 12 T 60 12 T 90 12 T 120 12 T 150 12 T 180 12 T 210 12 T 240 12" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
                    </svg>
                </div>
            </div>
        </div>
    }
}

/// Faixa de confiança logo abaixo do hero: são os sistemas reais que já entram pelo LoginHUB, não logos de cliente inventados.
#[component]
pub fn Trust() -> impl IntoView {
    view! {
        <section class="border-y border-border-soft bg-surface/40 py-8">
            <div class="aw-container text-center">
                <p class="text-xs font-semibold uppercase tracking-[0.2em] text-muted">{tt("trust.title")}</p>
                <ul class="mt-5 flex flex-wrap items-center justify-center gap-x-10 gap-y-3">
                    {move || textos(d("trust.apps")).into_iter().map(|app| view! {
                        <li class="text-sm font-semibold tracking-tight text-muted">{app}</li>
                    }).collect_view()}
                </ul>
            </div>
        </section>
    }
}

#[component]
pub fn Problem() -> impl IntoView {
    const ICONES: [&str; 3] = ["list-checks", "key-square", "shield-alert"];
    view! {
        <section id="problema" class="aw-section border-t border-border-soft bg-surface/40">
            <div class="aw-container">
                <SectionHeading kicker="problem.kicker" title="problem.title" lead="problem.lead" />

                <div class="mt-14 grid gap-6 md:grid-cols-3">
                    {move || lista(d("problem.cards")).into_iter().enumerate().map(|(i, c)| view! {
                        <article class="aw-card">
                            <span class="aw-icon"><Icone nome=ICONES[i.min(2)] class="h-5 w-5" /></span>
                            <h3 class="mt-5 text-lg font-semibold tracking-tight">{txt(c, "title")}</h3>
                            <p class="mt-3 text-sm leading-relaxed text-muted">{txt(c, "body")}</p>
                        </article>
                    }).collect_view()}
                </div>
            </div>
        </section>
    }
}

/// Linhas de destaque que alternam de lado, como na home do 1Password. As imagens são desenhadas aqui (HTML + SVG).
#[component]
pub fn HighlightRows() -> impl IntoView {
    const COFRE: [&str; 4] = ["Instagram @suamarca", "Meta Business Suite", "Google Ads", "Banco · acesso PJ"];
    view! {
        <section id="destaques" class="aw-section">
            <div class="aw-container space-y-24 md:space-y-32">
                {move || lista(d("highlights")).into_iter().enumerate().map(|(i, row)| {
                    let id = txt(row, "id");
                    let inverso = i % 2 == 1;
                    view! {
                        <div class="grid items-center gap-10 md:grid-cols-2 md:gap-16">
                            <div class=if inverso { "md:order-2" } else { "" }>
                                <p class="text-xs font-semibold uppercase tracking-[0.2em] text-accent">{txt(row, "kicker")}</p>
                                <h2 class="aw-title mt-3">{txt(row, "title")}</h2>
                                <p class="aw-lead mt-5">{txt(row, "body")}</p>
                                <ul class="mt-6 space-y-2.5">
                                    {textos(&row["points"]).into_iter().map(|p| view! {
                                        <li class="flex gap-2.5 text-sm">
                                            <Icone nome="check" class="mt-0.5 h-4 w-4 shrink-0 text-accent" />
                                            <span class="text-muted">{p}</span>
                                        </li>
                                    }).collect_view()}
                                </ul>
                                {(i == 0).then(|| view! { <button class="aw-btn aw-btn-primary mt-8" on:click=move |_| ir_para_formulario()>{t("finalCta.buy")}</button> })}
                            </div>

                            <div class=if inverso { "md:order-1" } else { "" } aria-hidden="true">
                                <div class="relative">
                                    <div class="absolute -inset-5 rounded-[2rem] bg-gradient-to-br from-accent/20 to-accent-2/10 blur-2xl"></div>
                                    <div class="relative rounded-xl2 border border-border-soft bg-surface/95 p-5 shadow-2xl">
                                        {match id.as_str() {
                                            "vault" => view! {
                                                <div class="flex items-center gap-2.5 border-b border-border-soft pb-4">
                                                    <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="lock" class="h-4 w-4" /></span>
                                                    <div>
                                                        <p class="text-sm font-semibold">{t("showcase.vault.title")}</p>
                                                        <p class="text-[0.7rem] uppercase tracking-widest text-muted">{t("showcase.vault.lock")}</p>
                                                    </div>
                                                </div>
                                                <ul class="mt-4 space-y-2.5">
                                                    {COFRE.map(|e| view! {
                                                        <li class="flex items-center justify-between rounded-lg border border-border-soft bg-surface-2/70 px-3.5 py-3">
                                                            <span class="flex items-center gap-2.5 text-sm font-medium"><Icone nome="key-round" class="h-4 w-4 text-accent" />{e}</span>
                                                            <span class="font-mono text-xs tracking-[0.2em] text-muted">"••••••••"</span>
                                                        </li>
                                                    }).into_iter().collect_view()}
                                                </ul>
                                            }.into_any(),
                                            "totp" => view! {
                                                <div class="flex items-center gap-2.5 border-b border-border-soft pb-4">
                                                    <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="shield-check" class="h-4 w-4" /></span>
                                                    <p class="text-sm font-semibold">{t("showcase.code.title")}</p>
                                                </div>
                                                <div class="mt-5 rounded-xl border border-border-soft bg-surface-2/70 px-4 py-6 text-center">
                                                    <p class="text-[0.7rem] uppercase tracking-widest text-muted">{t("showcase.code.label")}</p>
                                                    <p class="mt-2 whitespace-nowrap font-mono text-4xl font-bold tracking-[0.12em] text-accent">"482 913"</p>
                                                    <div class="mx-auto mt-5 h-1.5 w-2/3 overflow-hidden rounded-full bg-border-soft"><div class="h-full w-3/5 rounded-full bg-accent"></div></div>
                                                    <p class="mt-2 text-xs text-muted">{t("showcase.code.renews")}</p>
                                                </div>
                                            }.into_any(),
                                            "share" => view! {
                                                <div class="flex items-center gap-2.5 border-b border-border-soft pb-4">
                                                    <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="users" class="h-4 w-4" /></span>
                                                    <p class="text-sm font-semibold">{t("highlights.2.kicker")}" · Redes sociais"</p>
                                                </div>
                                                <div class="mt-4 space-y-3">
                                                    <div class="flex items-center justify-between rounded-lg border border-border-soft bg-surface-2/70 px-3.5 py-3 text-sm">
                                                        <span class="text-muted">"marina@suaempresa.com"</span>
                                                        <span class="rounded-full bg-accent/15 px-2.5 py-0.5 text-xs font-semibold text-accent">"Edição"</span>
                                                    </div>
                                                    <div class="rounded-lg border border-accent/30 bg-accent/5 px-3.5 py-3">
                                                        <p class="text-[0.65rem] uppercase tracking-widest text-muted">"Código de verificação"</p>
                                                        <p class="mt-1 font-mono text-sm font-semibold tracking-wider">"K7QM · 2XPA · 9RTD · WE4B · H8NC"</p>
                                                    </div>
                                                    <div class="flex items-center justify-between rounded-lg border border-border-soft px-3.5 py-3 text-sm">
                                                        <span class="flex items-center gap-2"><Icone nome="users" class="h-4 w-4 text-accent" />"joao@agencia.com"</span>
                                                        <span class="rounded-full bg-border-soft px-2.5 py-0.5 text-xs font-semibold text-muted">"Leitura"</span>
                                                    </div>
                                                </div>
                                            }.into_any(),
                                            _ => view! {
                                                <div class="mx-auto w-44 rounded-[2rem] border border-border-soft bg-surface-2 p-2">
                                                    <div class="rounded-[1.5rem] bg-bg px-4 pb-6 pt-8">
                                                        <span class="aw-icon !h-10 !w-10 !rounded-xl"><Icone nome="smartphone" class="h-5 w-5" /></span>
                                                        <p class="mt-4 text-base font-bold tracking-tight">"LoginHUB"</p>
                                                        <p class="mt-1 flex items-center gap-1.5 text-[0.65rem] text-muted"><Icone nome="fingerprint" class="h-3.5 w-3.5 text-accent" />"Abrir com a digital"</p>
                                                        <span class="aw-btn aw-btn-primary mt-6 !w-full !py-2 text-xs">"Abrir"</span>
                                                    </div>
                                                </div>
                                            }.into_any(),
                                        }}
                                    </div>
                                </div>
                            </div>
                        </div>
                    }
                }).collect_view()}
            </div>
        </section>
    }
}

#[component]
pub fn Features() -> impl IntoView {
    const ICONES: [&str; 8] = ["lock", "shield-check", "fingerprint", "smartphone", "timer", "waypoints", "user-cog", "layers"];
    view! {
        <section id="recursos" class="aw-section border-t border-border-soft bg-surface/40">
            <div class="aw-container">
                <SectionHeading center=true kicker="features.kicker" title="features.title" lead="features.lead" />

                <div class="mt-14 grid gap-6 sm:grid-cols-2 lg:grid-cols-4">
                    {move || lista(d("features.items")).into_iter().enumerate().map(|(i, item)| view! {
                        <article class="aw-card">
                            <span class="aw-icon"><Icone nome=ICONES[i.min(7)] class="h-5 w-5" /></span>
                            <h3 class="mt-5 text-base font-semibold tracking-tight">{txt(item, "title")}</h3>
                            <p class="mt-2.5 text-sm leading-relaxed text-muted">{txt(item, "body")}</p>
                        </article>
                    }).collect_view()}
                </div>
            </div>
        </section>
    }
}

/// Passos numerados da instalação (Android / iOS).
fn passos_instalacao(caminho: &'static str) -> impl IntoView {
    view! {
        <article class="aw-card">
            <h4 class="text-base font-semibold tracking-tight">{tt(format!("showcase.install.{caminho}.name"))}</h4>
            <ol class="mt-4 space-y-3">
                {move || textos(d(&format!("showcase.install.{caminho}.steps"))).into_iter().enumerate().map(|(n, passo)| view! {
                    <li class="flex gap-3 text-sm text-muted">
                        <span class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-accent/15 text-xs font-bold text-accent">{n + 1}</span>
                        <span class="pt-0.5 leading-relaxed">{passo}</span>
                    </li>
                }).collect_view()}
            </ol>
        </article>
    }
}

/// Três telas do app em moldura de celular (desenhadas aqui, nenhuma captura real) e a instalação no celular.
#[component]
pub fn Showcase() -> impl IntoView {
    const DIGITOS: [&str; 6] = ["4", "8", "2", "", "", ""];
    view! {
        <section id="app" class="aw-section border-t border-border-soft">
            <div class="aw-container">
                <SectionHeading center=true kicker="showcase.kicker" title="showcase.title" lead="showcase.lead" />

                <div class="mt-14 grid items-start gap-10 sm:grid-cols-3 sm:gap-6">
                    {move || lista(d("showcase.screens")).into_iter().enumerate().map(|(i, tela)| view! {
                        <figure class=format!("mx-auto w-full max-w-[15rem] {}", if i == 1 { "sm:-mt-6" } else { "" })>
                            <div class="rounded-[2.2rem] border border-border-soft bg-surface-2 p-2.5 shadow-2xl">
                                <div class="relative h-[26rem] overflow-hidden rounded-[1.7rem] bg-bg" aria-hidden="true">
                                    <span class="absolute left-1/2 top-2 h-1.5 w-16 -translate-x-1/2 rounded-full bg-border-soft"></span>
                                    {match i {
                                        0 => view! {
                                            <div class="flex h-full flex-col px-5 pb-6 pt-12">
                                                <span class="aw-icon !h-11 !w-11 !rounded-xl"><Icone nome="shield-check" class="h-5 w-5" /></span>
                                                <p class="mt-5 text-lg font-bold tracking-tight">{t("showcase.login.title")}</p>
                                                <p class="mt-1 text-[0.7rem] leading-snug text-muted">{t("showcase.login.hint")}</p>
                                                <p class="mt-6 text-[0.7rem] font-medium text-muted">{t("showcase.login.field")}</p>
                                                <div class="mt-2 flex gap-1.5">
                                                    {DIGITOS.map(|dg| view! {
                                                        <span class=format!("flex h-10 flex-1 items-center justify-center rounded-lg border bg-surface text-base font-bold {}", if dg.is_empty() { "border-border-soft text-muted" } else { "border-accent/60 text-fg" })>{dg}</span>
                                                    }).into_iter().collect_view()}
                                                </div>
                                                <span class="aw-btn aw-btn-primary mt-auto !w-full !py-2.5 text-sm">{t("showcase.login.button")}</span>
                                            </div>
                                        }.into_any(),
                                        1 => view! {
                                            <div class="flex h-full flex-col px-4 pb-5 pt-12">
                                                <div class="flex items-center justify-between">
                                                    <p class="text-lg font-bold tracking-tight">{t("showcase.vault.title")}</p>
                                                    <Icone nome="fingerprint" class="h-5 w-5 text-accent" />
                                                </div>
                                                <p class="mt-1 flex items-center gap-1.5 text-[0.65rem] uppercase tracking-widest text-muted">
                                                    <Icone nome="lock" class="h-3 w-3" />" "{t("showcase.vault.lock")}
                                                </p>
                                                <ul class="mt-5 space-y-2">
                                                    {textos(d("showcase.vault.entries")).into_iter().map(|e| view! {
                                                        <li class="flex items-center justify-between rounded-lg border border-border-soft bg-surface px-3 py-2.5">
                                                            <span class="flex items-center gap-2 truncate text-xs font-medium"><Icone nome="key-round" class="h-3.5 w-3.5 shrink-0 text-accent" />{e}</span>
                                                            <span class="font-mono text-[0.65rem] tracking-[0.2em] text-muted">"••••"</span>
                                                        </li>
                                                    }).collect_view()}
                                                </ul>
                                            </div>
                                        }.into_any(),
                                        _ => view! {
                                            <div class="flex h-full flex-col px-4 pb-5 pt-12">
                                                <p class="text-lg font-bold tracking-tight">{t("showcase.code.title")}</p>
                                                <p class="mt-1 truncate text-xs text-muted">{t("showcase.code.user")}</p>
                                                <div class="mt-5 rounded-xl border border-border-soft bg-surface px-4 py-5 text-center">
                                                    <p class="text-[0.65rem] uppercase tracking-widest text-muted">{t("showcase.code.label")}</p>
                                                    <p class="mt-2 whitespace-nowrap font-mono text-[1.65rem] font-bold tracking-[0.1em] text-accent">"482 913"</p>
                                                    <div class="mx-auto mt-4 h-1.5 w-full overflow-hidden rounded-full bg-border-soft"><div class="h-full w-3/5 rounded-full bg-accent"></div></div>
                                                    <p class="mt-2 text-[0.65rem] text-muted">{t("showcase.code.renews")}</p>
                                                </div>
                                            </div>
                                        }.into_any(),
                                    }}
                                </div>
                            </div>
                            <figcaption class="mt-4 text-center text-sm font-medium text-muted">{txt(tela, "caption")}</figcaption>
                        </figure>
                    }).collect_view()}
                </div>

                <div class="mx-auto mt-20 max-w-4xl">
                    <div class="text-center">
                        <span class="aw-icon mx-auto"><Icone nome="smartphone" class="h-5 w-5" /></span>
                        <h3 class="mt-4 text-xl font-bold tracking-tight">{tt("showcase.install.title")}</h3>
                        <p class="mx-auto mt-2 max-w-md text-sm leading-relaxed text-muted">{tt("showcase.install.lead")}</p>
                    </div>

                    <div class="mt-8 grid gap-6 md:grid-cols-2">
                        {passos_instalacao("android")}
                        {passos_instalacao("ios")}
                    </div>

                    <div class="mt-8 text-center">
                        <a href=LOGINHUB_URL class="aw-btn aw-btn-ghost">
                            {tt("showcase.install.open")}
                            <Icone nome="external-link" class="h-4 w-4" />
                        </a>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn HowItWorks() -> impl IntoView {
    const ICONES: [&str; 3] = ["credit-card", "shield-check", "smartphone"];
    view! {
        <section id="como-funciona" class="aw-section border-t border-border-soft bg-surface/40">
            <div class="aw-container">
                <SectionHeading center=true kicker="how.kicker" title="how.title" />

                <ol class="relative mt-14 grid gap-6 md:grid-cols-3">
                    <div class="absolute inset-x-[16%] top-11 hidden h-px bg-gradient-to-r from-transparent via-accent/40 to-transparent md:block" aria-hidden="true"></div>

                    {move || lista(d("how.steps")).into_iter().enumerate().map(|(i, passo)| view! {
                        <li class="aw-card relative text-center">
                            <span class="aw-icon mx-auto !h-12 !w-12 bg-bg"><Icone nome=ICONES[i.min(2)] class="h-5 w-5" /></span>
                            <span class="mt-4 block text-xs font-bold tracking-[0.3em] text-accent">{format!("{:02}", i + 1)}</span>
                            <h3 class="mt-2 text-lg font-semibold tracking-tight">{txt(passo, "title")}</h3>
                            <p class="mt-3 text-sm leading-relaxed text-muted">{txt(passo, "body")}</p>
                        </li>
                    }).collect_view()}
                </ol>
            </div>
        </section>
    }
}

#[component]
pub fn Security() -> impl IntoView {
    const ICONES: [&str; 4] = ["eye-off", "shield-check", "user-cog", "monitor-smartphone"];
    view! {
        <section id="seguranca" class="aw-section">
            <div class="aw-container">
                <SectionHeading center=true kicker="security.kicker" title="security.title" lead="security.lead" />

                <div class="mt-14 grid gap-6 sm:grid-cols-2 lg:grid-cols-4">
                    {move || lista(d("security.items")).into_iter().enumerate().map(|(i, item)| view! {
                        <article class="aw-card border-accent/15">
                            <span class="aw-icon"><Icone nome=ICONES[i.min(3)] class="h-5 w-5" /></span>
                            <h3 class="mt-5 text-base font-semibold tracking-tight">{txt(item, "title")}</h3>
                            <p class="mt-2.5 text-sm leading-relaxed text-muted">{txt(item, "body")}</p>
                        </article>
                    }).collect_view()}
                </div>
            </div>
        </section>
    }
}

/// O que se leva à esquerda, os dados à direita. O formulário fica à vista porque é obrigatório para pagar.
#[component]
pub fn Pricing() -> impl IntoView {
    view! {
        <section id="preco" class="aw-section border-t border-border-soft bg-surface/40">
            <div class="aw-container">
                <SectionHeading center=true kicker="pricing.kicker" title="pricing.title" lead="pricing.lead" />

                <div class="mx-auto mt-14 grid max-w-5xl items-start gap-6 lg:grid-cols-2">
                    {move || lista(d("pricing.plans")).into_iter().map(|plano| {
                        let selo = txt(plano, "badge");
                        view! {
                            <article class="aw-card">
                                <div class="flex items-start justify-between gap-3">
                                    <h3 class="text-lg font-semibold tracking-tight">{txt(plano, "name")}</h3>
                                    {(!selo.is_empty()).then(|| view! { <span class="rounded-full border border-accent/30 bg-accent/10 px-2.5 py-1 text-[0.7rem] font-semibold text-accent">{selo}</span> })}
                                </div>

                                <p class="mt-5 flex flex-wrap items-baseline gap-x-2">
                                    <span class="text-4xl font-extrabold tracking-tight">{txt(plano, "price")}</span>
                                    <span class="text-sm text-muted">{txt(plano, "period")}</span>
                                </p>

                                <ul class="mt-7 space-y-3">
                                    {textos(&plano["features"]).into_iter().map(|f| view! {
                                        <li class="flex gap-2.5 text-sm">
                                            <Icone nome="check" class="mt-0.5 h-4 w-4 shrink-0 text-accent" />
                                            <span class="text-muted">{f}</span>
                                        </li>
                                    }).collect_view()}
                                </ul>

                                <p class="mt-7 border-t border-border-soft pt-5 text-xs leading-relaxed text-muted">{t("pricing.note")}</p>
                            </article>
                        }
                    }).collect_view()}

                    <CheckoutForm />
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn Faq() -> impl IntoView {
    view! {
        <section id="faq" class="aw-section border-t border-border-soft">
            <div class="aw-container">
                <SectionHeading center=true kicker="faq.kicker" title="faq.title" />
                <div class="mx-auto mt-12 max-w-3xl divide-y divide-border-soft rounded-xl2 border border-border-soft bg-surface/60">
                    {move || lista(d("faq.items")).into_iter().map(|item| view! {
                        <details class="group px-5 py-4">
                            <summary class="flex cursor-pointer list-none items-center justify-between gap-4 text-base font-semibold tracking-tight">
                                {txt(item, "q")}
                                <Icone nome="chevron-down" class="h-4 w-4 shrink-0 text-muted transition-transform group-open:rotate-180" />
                            </summary>
                            <p class="mt-3 text-sm leading-relaxed text-muted">{txt(item, "a")}</p>
                        </details>
                    }).collect_view()}
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn FinalCta() -> impl IntoView {
    view! {
        <section class="aw-section">
            <div class="aw-container">
                <div class="relative overflow-hidden rounded-xl2 border border-accent/25 bg-surface px-6 py-16 text-center md:px-16">
                    <div class="absolute inset-0 aw-glow" aria-hidden="true"></div>

                    <div class="relative">
                        <h2 class="aw-title">{tt("finalCta.title")}</h2>
                        <p class="aw-lead mx-auto mt-5">{tt("finalCta.body")}</p>

                        <div class="mt-10 flex flex-wrap justify-center gap-3">
                            <button class="aw-btn aw-btn-primary" on:click=move |_| ir_para_formulario()>
                                {tt("finalCta.buy")}
                                <Icone nome="arrow-right" class="h-4 w-4" />
                            </button>
                            <a href=CONTACT_URL class="aw-btn aw-btn-ghost">
                                <Icone nome="mail" class="h-4 w-4" />
                                {tt("finalCta.contact")}
                            </a>
                        </div>
                    </div>
                </div>
            </div>
        </section>
    }
}

#[component]
pub fn Footer() -> impl IntoView {
    let ano = js_sys::Date::new_0().get_full_year();
    let link = |href: &'static str, chave: &'static str| view! { <li><a href=href class="text-muted transition-colors hover:text-fg">{tt(format!("footer.links.{chave}"))}</a></li> };
    view! {
        <footer class="border-t border-border-soft bg-surface/60">
            <div class="aw-container grid gap-10 py-14 md:grid-cols-[1.4fr_1fr_1fr_1fr]">
                <div>
                    <a href="#topo" class="flex items-center gap-2.5 font-bold tracking-tight">
                        <span class="aw-icon !h-9 !w-9 !rounded-lg"><Icone nome="shield" class="h-4.5 w-4.5" /></span>
                        <span class="text-[0.95rem] leading-tight">
                            "LoginHUB"
                            <span class="block text-[0.62rem] font-medium uppercase tracking-[0.16em] text-muted">"Technology Astrał wave"</span>
                        </span>
                    </a>
                    <p class="mt-5 max-w-xs text-sm leading-relaxed text-muted">{tt("footer.tagline")}</p>
                </div>

                <div>
                    <h2 class="text-xs font-semibold uppercase tracking-[0.18em] text-muted">{tt("footer.product")}</h2>
                    <ul class="mt-4 space-y-2.5 text-sm">{link("#recursos", "features")}{link("#preco", "pricing")}{link(LOGINHUB_URL, "app")}</ul>
                </div>

                <div>
                    <h2 class="text-xs font-semibold uppercase tracking-[0.18em] text-muted">{tt("footer.company")}</h2>
                    <ul class="mt-4 space-y-2.5 text-sm">{link(LABEL_URL, "label")}{link(ARTIST_URL, "artist")}{link(CONTACT_URL, "contact")}</ul>
                </div>

                <div>
                    <h2 class="text-xs font-semibold uppercase tracking-[0.18em] text-muted">{tt("footer.legal")}</h2>
                    <ul class="mt-4 space-y-2.5 text-sm">{link(PRIVACY_URL, "privacy")}{link(TERMS_URL, "terms")}</ul>
                </div>
            </div>

            <div class="border-t border-border-soft">
                <div class="aw-container flex flex-col items-center justify-between gap-3 py-6 text-xs text-muted sm:flex-row">
                    <p>"© "{ano}" Astrał wave Label. "{tt("footer.rights")}</p>
                    <p class="rounded-full border border-border-soft px-3 py-1.5">{tt("footer.badge")}</p>
                </div>
            </div>
        </footer>
    }
}
