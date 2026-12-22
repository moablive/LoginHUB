/**
 * Teste do checkout e da conferência da venda contra um Mercado Pago de mentira (mp-falso.ts), SÓ na API Rust (a Node não aceita trocar o
 * endereço do Mercado Pago). Percorre: assinar → aviso (cartão autorizado) → conta criada e e-mail → mensalidades e comissão → módulos no app
 * → aviso repetido (idempotente) → pausa → volta → cancelamento. Cada conferência vira uma linha `[nome, deu certo?]`.
 *
 *   venda-mp.ts <base da API Rust> <base do mock> <marca>
 */
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, mock, marca] = process.argv.slice(2) as string[];
const CHAVE = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];
const resultados: Array<[string, boolean, unknown?]> = [];
const confere = (nome: string, ok: boolean, detalhe?: unknown) => resultados.push([nome, ok, ok ? undefined : detalhe]);
let seq = 0;
const chamar = async (url: string, metodo = 'GET', corpo?: unknown, cab: Record<string, string> = {}) => {
    seq += 1;
    const r = await fetch(url, { method: metodo, headers: { 'content-type': 'application/json', 'x-real-ip': `10.249.7.${seq}`, ...cab }, body: corpo === undefined ? undefined : JSON.stringify(corpo) });
    const t = await r.text();
    let v: any = t;
    try { v = JSON.parse(t); } catch { /* texto */ }
    return { status: r.status, corpo: v };
};
const MESTRE = { 'x-api-key': CHAVE };
const email = `rsteste-mp-${marca}@exemplo.invalid`;
const APP = 4;

async function limpar() {
    await q(`delete from assinatura_pagamentos where assinatura_id in (select id from assinaturas where email like 'rsteste-%')`);
    await q(`delete from assinaturas where email like 'rsteste-%'`);
    await q(`delete from afiliados where codigo like 'rsteste-%'`);
    for (const t of ['login_aparelhos', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id in (select id from usuarios where email like 'rsteste-%')`);
    await q(`delete from usuarios where email like 'rsteste-%'`);
}

async function main() {
    const [plano] = await q(`select valor::float v, meses_ano from planos_app where app_id = $1`, [APP]);
    const modulos = (await q(`select modulo, mensal::float m from planos_modulos where app_id = $1 and ativo = true order by ordem`, [APP])).map((m) => m.modulo as string);
    confere('o app 4 tem plano e módulos (a conferência depende disto)', !!plano && modulos.length > 0, { plano, modulos });
    const [af] = await q(`insert into afiliados (app_id, nome, codigo, comissao_pct, ativo) values ($1, 'Rsteste Afiliado', $2, 10, true) returning id`, [APP, `rsteste-af-${marca}`]);

    const a1 = await chamar(`${base}/venda/apps/${APP}/assinar`, 'POST', { nome: 'Rsteste Mp', email, telefone: '(11) 97777-6666', modulos, ciclo: 'mensal', ref: `rsteste-af-${marca}` });
    confere('assinar devolve a página de pagamento e a referência', a1.status === 201 && String(a1.corpo.url).startsWith('https://mp.invalid/checkout/') && /^LH-4-[0-9a-f]{24}$/.test(a1.corpo.ref), a1);
    const ref = a1.corpo.ref as string;
    const visto0 = (await chamar(`${mock}/_visto`)).corpo as any[];
    const criou = visto0.find((v) => v.metodo === 'POST' && v.caminho === '/preapproval');
    confere('o pedido ao Mercado Pago leva o preço do banco, o e-mail e a referência', !!criou && criou.corpo.external_reference === ref && criou.corpo.payer_email === email && criou.corpo.auto_recurring.frequency === 1 && Math.abs(criou.corpo.auto_recurring.transaction_amount - plano.v) < 0.001 && criou.corpo.back_url.endsWith(`/assine/obrigado?pedido=${ref}`), criou);
    let [linha] = await q(`select status, mp_preapproval_id, afiliado_id, ciclo, usuario_id from assinaturas where ref = $1`, [ref]);
    confere('a linha nasce iniciada, com o id do Mercado Pago e o afiliado', linha?.status === 'iniciada' && linha.mp_preapproval_id === 'PRE1' && linha.afiliado_id === af.id && linha.ciclo === 'mensal', linha);

    const c0 = await chamar(`${base}/venda/assinaturas/${ref}`);
    confere('volta do checkout antes de autorizar: ainda não liberado', c0.status === 200 && c0.corpo.acesso_liberado === false && c0.corpo.status === 'iniciada', c0);

    // O cartão foi autorizado: o aviso do Mercado Pago ativa a assinatura.
    await chamar(`${mock}/_estado`, 'POST', {
        preaprovacoes: { PRE1: { status: 'authorized' } },
        faturas: [{ transaction_amount: plano.v, payment: { id: 111, status: 'approved' }, debit_date: '2026-12-22T10:00:00.000-03:00' }],
        pagamentos: [{ id: 222, status: 'approved', transaction_amount: plano.v, date_approved: '2026-12-22T11:00:00.000-03:00' }, { id: 333, status: 'rejected', transaction_amount: plano.v }],
    });
    const w1 = await chamar(`${base}/venda/webhook-mp`, 'POST', { type: 'subscription_preapproval', data: { id: 'PRE1' } });
    confere('o aviso responde 200', w1.status === 200 && w1.corpo.ok === true, w1);
    [linha] = await q(`select id, status, usuario_id, proxima_cobranca::text pc, conferida_em is not null conf from assinaturas where ref = $1`, [ref]);
    confere('a assinatura fica ativa, conferida, com a próxima cobrança em UTC', linha.status === 'ativa' && linha.conf && String(linha.pc).startsWith('2027-01-20 14:00:00'), linha);
    const [conta] = await q(`select id, status, app_id, nome from usuarios where lower(email) = $1`, [email]);
    confere('a conta do cliente nasce ativa no app', !!conta && conta.status === 'ativo' && conta.app_id === APP && linha.usuario_id === conta.id, { conta, linha });
    const pags = await q(`select mp_payment_id, valor::float v, comissao_pct::float pct, comissao_valor::float cv, afiliado_id from assinatura_pagamentos where assinatura_id = $1 order by mp_payment_id`, [linha.id]);
    confere('duas mensalidades aprovadas (a recusada fica de fora), com a comissão de 10%', pags.length === 2 && pags.every((p) => p.pct === 10 && Math.abs(p.cv - p.v / 10) < 0.011 && p.afiliado_id === af.id), pags);
    const visto1 = (await chamar(`${mock}/_visto`)).corpo as any[];
    const mods = visto1.find((v) => v.metodo === 'PUT' && v.caminho === `/api/bot/modulos/${conta?.id}`);
    confere('o app recebe os módulos da conta com a chave de serviço e o prazo com carência', !!mods && mods.corpo.ativo === true && JSON.stringify(mods.corpo.modulos) === JSON.stringify(modulos) && mods.corpo.origem === 'hub' && String(mods.corpo.ate).startsWith('2027-01-2') && !!mods.chave, mods);

    const antes = { contas: (await q(`select count(*)::int n from usuarios where lower(email) = $1`, [email]))[0].n, pags: pags.length };
    await chamar(`${base}/venda/webhook-mp`, 'POST', { type: 'subscription_preapproval', data: { id: 'PRE1' } });
    const depois = { contas: (await q(`select count(*)::int n from usuarios where lower(email) = $1`, [email]))[0].n, pags: (await q(`select count(*)::int n from assinatura_pagamentos where assinatura_id = $1`, [linha.id]))[0].n };
    confere('aviso repetido não duplica conta nem mensalidade', antes.contas === depois.contas && antes.pags === depois.pags, { antes, depois });
    const c1 = await chamar(`${base}/venda/assinaturas/${ref}`);
    confere('volta do checkout depois de autorizar: liberado', c1.status === 200 && c1.corpo.acesso_liberado === true && c1.corpo.email === email, c1);
    const svc = await chamar(`${base}/venda/servico/apps/${APP}/usuarios/${conta.id}/plano`, 'GET', undefined, { 'x-api-key': process.env.ENTITLEMENT_KEY_4 as string });
    confere('o app vendido lê o plano da conta', svc.status === 200 && svc.corpo.assinatura?.status === 'ativa' && JSON.stringify(svc.corpo.assinatura.modulos) === JSON.stringify(modulos), svc);

    // Pausa e volta: a conta para de entrar e depois volta.
    await chamar(`${mock}/_estado`, 'POST', { preaprovacoes: { PRE1: { status: 'paused' } } });
    await chamar(`${base}/venda/webhook-mp`, 'POST', { type: 'subscription_preapproval', data: { id: 'PRE1' } });
    const pausada = (await q(`select s.status, u.status us from assinaturas s join usuarios u on u.id = s.usuario_id where s.ref = $1`, [ref]))[0];
    confere('pausada: a conta fica inativa', pausada.status === 'pausada' && pausada.us === 'inativo', pausada);
    await chamar(`${mock}/_estado`, 'POST', { preaprovacoes: { PRE1: { status: 'authorized' } } });
    await chamar(`${base}/venda/webhook-mp`, 'POST', { type: 'subscription_preapproval', data: { id: 'PRE1' } });
    const volta = (await q(`select s.status, u.status us, (select count(*)::int from usuarios x where lower(x.email) = $2) n from assinaturas s join usuarios u on u.id = s.usuario_id where s.ref = $1`, [ref, email]))[0];
    confere('autorizada de novo: a mesma conta volta a ficar ativa (sem conta nova)', volta.status === 'ativa' && volta.us === 'ativo' && volta.n === 1, volta);

    // Cancelamento pelo painel: para de cobrar no Mercado Pago; o acesso segue até o fim do período pago.
    const [ass] = await q(`select id from assinaturas where ref = $1`, [ref]);
    const canc = await chamar(`${base}/admin/assinaturas/${ass.id}/cancelar`, 'POST', undefined, MESTRE);
    const visto2 = (await chamar(`${mock}/_visto`)).corpo as any[];
    confere('cancelar manda PUT cancelled ao Mercado Pago e responde 200', canc.status === 200 && visto2.some((v) => v.metodo === 'PUT' && v.caminho === '/preapproval/PRE1' && v.corpo.status === 'cancelled'), canc);
    const cancelada = (await q(`select s.status, s.cancelada_em is not null c, u.status us from assinaturas s join usuarios u on u.id = s.usuario_id where s.ref = $1`, [ref]))[0];
    confere('cancelada dentro do período pago: segue entrando (o app corta os módulos no vencimento)', cancelada.status === 'cancelada' && cancelada.c && cancelada.us === 'ativo', cancelada);
    const ultimaModulos = [...visto2].reverse().find((v) => v.metodo === 'PUT' && v.caminho.startsWith('/api/bot/modulos/'));
    confere('o app recebe os módulos até o fim do período', !!ultimaModulos && ultimaModulos.corpo.ativo === true, ultimaModulos);

    // A conferência periódica passa pelas assinaturas vivas sem quebrar (a de teste já está cancelada).
    const conf = await chamar(`${base}/admin/assinaturas/conferir`, 'POST', undefined, MESTRE);
    confere('conferir responde 200', conf.status === 200, conf);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(resultados)); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
