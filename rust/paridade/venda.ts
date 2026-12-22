/**
 * Roteiro de paridade da venda por assinatura (fase 7a): plano e preço, afiliados e comissões, cadastro de afiliado pela página de venda,
 * checkout (só o que falha ANTES de falar com o Mercado Pago), volta do checkout, aviso, chamadas de serviço do app vendido e painel.
 * Nada aqui chega ao Mercado Pago: o roteiro não faz pedido que abriria assinatura de verdade nem confere as assinaturas reais.
 * A MESMA sequência contra uma API (Node ou Rust), com apps e contas descartáveis (`rsteste-*`).
 *
 *   venda.ts <base> <prefixo-de-ip> <marca>
 */
// eslint-disable-next-line @typescript-eslint/no-var-requires
const bcrypt = require('bcryptjs');
// eslint-disable-next-line @typescript-eslint/no-var-requires
const { Pool } = require('pg');

const [base, ipBase, marca] = process.argv.slice(2) as string[];
const CHAVE = (process.env.MASTER_API_KEY || process.env.MASTER_KEY) as string;
const CHAVE_SERVICO = process.env.ENTITLEMENT_KEY_4 as string;
const pg = new Pool({ host: process.env.DB_HOST, port: Number(process.env.DB_PORT ?? 5432), database: process.env.DB_NAME, user: process.env.DB_USER, password: process.env.DB_PASSWORD });
const q = async (sql: string, p: unknown[] = []) => (await pg.query(sql, p)).rows as any[];

const apps: Record<string, number> = {};
const users: Record<string, number> = {};
const afs: Record<string, number> = {};
const asss: Record<string, number> = {};
const refs: string[] = [];

async function limpar() {
    const meus = `(select id from assinaturas where email like 'rsteste-%')`;
    await q(`delete from assinatura_pagamentos where assinatura_id in ${meus}`);
    await q(`delete from assinaturas where email like 'rsteste-%' or app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await q(`delete from afiliados where email like 'rsteste-%' or nome like 'Rsteste%' or app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await q(`delete from planos_modulos where app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await q(`delete from planos_app where app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    for (const t of ['login_aparelhos', 'usuarios_2fa']) await q(`delete from ${t} where usuario_id in (select id from usuarios where email like 'rsteste-%')`);
    await q(`delete from aplicativos where nome like 'rsteste-%'`);
    await q(`delete from usuarios where email like 'rsteste-%'`);
}

// ---- normalização
const ordenado = (v: unknown): unknown => (Array.isArray(v) ? v.map(ordenado) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v as object).sort().map((k) => [k, ordenado((v as any)[k])])) : v);
const rotulo = (reg: Record<string, number>, p: string, v: unknown) => {
    const e = Object.entries(reg).find(([, i]) => i === v || String(i) === v);
    return e ? `<${p}_${e[0]}>` : v;
};
const texto = (v: string): string => v.split(marca).join('<M>');
function normalizar(v: unknown, chave = '', pai: Record<string, unknown> | null = null): unknown {
    if (Array.isArray(v)) return v.map((x) => normalizar(x, chave, pai));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v as object).filter(([, x]) => x !== undefined).map(([k, x]) => [k, normalizar(x, k, v as Record<string, unknown>)]));
    if (typeof v === 'number') {
        if (['app_id', 'appId'].includes(chave)) return rotulo(apps, 'app', v);
        if (['usuario_id'].includes(chave)) return rotulo(users, 'user', v);
        if (['afiliado_id'].includes(chave)) return rotulo(afs, 'af', v);
        if (chave === 'id' && pai && 'comissao_efetiva_pct' in pai) return rotulo(afs, 'af', v);
        if (chave === 'id' && pai && 'mensalidades_pagas' in pai) return rotulo(asss, 'ass', v);
        return v;
    }
    if (typeof v !== 'string') return v;
    if (chave === 'documento') return '<doc>';
    if (/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) return '<data>';
    if (chave === 'ref' || chave === 'pedido') return v.replace(/^LH-\d+-[0-9a-f]{24}$/, '<ref>');
    return texto(v).replace(/ref=[\w-]+/g, 'ref=<codigo>');
}

const saida: [string, number, unknown][] = [];
let seq = 0;
type Cab = Record<string, string>;
const MESTRE: Cab = { 'x-api-key': CHAVE };
async function passo(nome: string, metodo: string, caminho: string, corpo?: unknown, cab: Cab = MESTRE) {
    seq += 1;
    const r = await fetch(`${base}${caminho}`, {
        method: metodo,
        headers: { 'content-type': 'application/json', 'x-real-ip': `${ipBase}.${seq}`, ...cab },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
    });
    const t = await r.text();
    let resp: unknown = t;
    try { resp = JSON.parse(t); } catch { /* texto puro */ }
    saida.push([nome, r.status, resp]);
    return resp as any;
}

const cpfDe = (nove: string): string => {
    const d = nove.split('').map(Number);
    const dv = (n: number) => { const r = (d.slice(0, n).reduce((s, x, i) => s + x * (n + 1 - i), 0) * 10) % 11; return r === 10 ? 0 : r; };
    d.push(dv(9)); d.push(dv(10));
    return d.join('');
};

async function main() {
    const hash = bcrypt.hashSync(`x-${marca}`, 4);
    const novoApp = async (n: string, url: string | null, bot: string | null = null) => {
        const [a] = await q(`insert into aplicativos (nome, status, usa_login_hub, platform_url, bot_url, email, documento, ordem) values ($1, 'ativo', true, $2, $3, $4, $5, 0) returning id`, [`rsteste-${n}-${marca}`, url, bot, `rsteste-${n}-${marca}@exemplo.invalid`, `rs${n}${marca}`.slice(0, 20)]);
        apps[n] = a.id;
    };
    await novoApp('v', 'https://v.exemplo.invalid/', 'https://t.me/rsteste_bot');
    await novoApp('m', 'https://m.exemplo.invalid');
    await novoApp('s', 'https://s.exemplo.invalid');
    await novoApp('x', null);
    await q(`insert into planos_app (app_id, valor, comissao_padrao_pct, descricao, ativo) values ($1, 49.90, 7.5, 'Plano de teste', true), ($2, 99.00, 5, 'Plano por módulos', true), ($3, 10, 5, 'Desligado', false)`, [apps.v, apps.m, apps.s]);
    await q(`insert into planos_modulos (app_id, modulo, nome, mensal, ordem, ativo) values ($1, 'a', 'Módulo A', 30, 1, true), ($1, 'b', 'Módulo B', 40, 2, true), ($1, 'c', 'Módulo C', 50, 3, false)`, [apps.m]);
    const novoUsuario = async (papel: string, app: string, email: string) => {
        const [u] = await q(`insert into usuarios (app_id, nome, email, senha_hash, nivel_acesso_id, status) values ($1, $2, $3, $4, 3, 'ativo') returning id`, [apps[app], `Pessoa ${papel}`, email, hash]);
        users[papel] = u.id;
    };
    await novoUsuario('conta', 'v', `rsteste-conta-${marca}@exemplo.invalid`);
    await novoUsuario('cliente', 'v', `rsteste-cliente-${marca}@exemplo.invalid`);
    const ass = async (nome: string, app: string, email: string, status: string, extra: { usuario?: string; afiliado?: number | null; preapproval?: string | null } = {}) => {
        const ref = `LH-${apps[app]}-${(Buffer.from(nome).toString('hex') + 'a'.repeat(24)).slice(0, 24)}`;
        const [r] = await q(`insert into assinaturas (app_id, usuario_id, afiliado_id, nome, email, valor, status, ref, mp_preapproval_id, ativada_em, proxima_cobranca) values ($1, $2, $3, $4, $5, 49.90, $6, $7, $8, ${status === 'iniciada' ? 'null' : "(now() at time zone 'utc') - interval '5 days'"}, (now() at time zone 'utc') + interval '25 days') returning id`,
            [apps[app], extra.usuario ? users[extra.usuario] : null, extra.afiliado ?? null, `Rsteste ${nome}`, email, status, ref, extra.preapproval ?? null]);
        asss[nome] = r.id;
        refs.push(ref);
        return ref;
    };

    // ---------- preço e plano (painel)
    await passo('plano: sem credencial', 'GET', `/admin/apps/${apps.v}/vendas`, undefined, {});
    await passo('plano: painel vazio de assinantes', 'GET', `/admin/apps/${apps.v}/vendas`);
    await passo('plano: painel de app sem plano', 'GET', `/admin/apps/${apps.x}/vendas`);
    await passo('plano: painel de app ilegível', 'GET', '/admin/apps/abc/vendas');
    await passo('plano: salvar de app inexistente', 'PUT', '/admin/apps/999999/plano', { valor: 10 });
    await passo('plano: preço zero', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: 0 });
    await passo('plano: preço ilegível', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: 'abc' });
    await passo('plano: comissão acima de 100', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: '49,90', comissao_padrao_pct: 101 });
    await passo('plano: salvar com vírgula e descrição', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: '1.234,50', comissao_padrao_pct: '12,5', descricao: '  Plano X  ' });
    await passo('plano: atualizar só o preço (mantém o resto)', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: 20 });
    await passo('plano: desligar', 'PUT', `/admin/apps/${apps.x}/plano`, { valor: 20, ativo: false });
    await passo('plano público: ativo', 'GET', `/venda/apps/${apps.v}/plano`);
    await passo('plano público: por módulos', 'GET', `/venda/apps/${apps.m}/plano`);
    await passo('plano público: desligado', 'GET', `/venda/apps/${apps.s}/plano`);
    await passo('plano público: sem plano', 'GET', `/venda/apps/${apps.x}/plano`);
    await passo('plano público: app inexistente', 'GET', '/venda/apps/999999/plano');
    await passo('plano público: id ilegível', 'GET', '/venda/apps/abc/plano');

    // ---------- afiliados (painel)
    await passo('afiliado: sem nome', 'POST', `/admin/apps/${apps.v}/afiliados`, { codigo: 'zz' });
    await passo('afiliado: e-mail ruim', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: 'Rsteste Um', email: 'ruim' });
    await passo('afiliado: código curto', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: 'X', codigo: '!' });
    await passo('afiliado: comissão ruim', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: 'Rsteste Um', comissao_pct: 150 });
    await passo('afiliado: app inexistente', 'POST', '/admin/apps/999999/afiliados', { nome: 'Rsteste Um' });
    await passo('afiliado: criar', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: 'Rsteste Um', email: `RSTESTE-af1-${marca}@Exemplo.invalid`, chave_pix: '  pix-um  ', codigo: `rs-um-${marca}`, comissao_pct: '10' });
    await passo('afiliado: código repetido', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: 'Rsteste Dois', codigo: `rs-um-${marca}` });
    await passo('afiliado: criar sem código (sai do nome)', 'POST', `/admin/apps/${apps.v}/afiliados`, { nome: `Rsteste Café ${marca}`, comissao_pct: null });
    let painel = await passo('afiliado: lista no painel', 'GET', `/admin/apps/${apps.v}/vendas`);
    painel.afiliados.forEach((a: any, i: number) => { afs[`a${i}`] = a.id; });
    const [af1, af2] = painel.afiliados;
    await passo('afiliado: atualizar', 'PUT', `/admin/afiliados/${af1.id}`, { nome: 'Rsteste Um B', email: `rsteste-af1-${marca}@exemplo.invalid`, codigo: `rs-um-${marca}`, comissao_pct: '' });
    await passo('afiliado: atualizar para código em uso', 'PUT', `/admin/afiliados/${af2.id}`, { nome: 'Rsteste Dois', codigo: `rs-um-${marca}` });
    await passo('afiliado: atualizar inexistente', 'PUT', '/admin/afiliados/999999', { nome: 'Rsteste Z' });
    await passo('plano público com o link do afiliado', 'GET', `/venda/apps/${apps.v}/plano?ref=${encodeURIComponent(`RS-um-${marca}`)}`);
    await passo('plano público com link desconhecido', 'GET', `/venda/apps/${apps.v}/plano?ref=nao-existe`);

    // ---------- cadastro de afiliado pela página de venda
    const cpf = cpfDe(`5${marca.slice(-6)}01`);
    const cadastro = { nome: 'Rsteste Maria Souza', email: `rsteste-maria-${marca}@exemplo.invalid`, telefone: '(11) 98888-7777', documento: cpf };
    await passo('cadastro: plano desligado', 'POST', `/venda/apps/${apps.s}/afiliados`, cadastro);
    await passo('cadastro: nome de uma palavra', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, nome: 'Maria' });
    await passo('cadastro: e-mail ruim', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, email: 'ruim' });
    await passo('cadastro: telefone curto', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, telefone: '123' });
    await passo('cadastro: CPF ruim', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, documento: '11111111111' });
    await passo('cadastro: certo', 'POST', `/venda/apps/${apps.v}/afiliados`, cadastro);
    await passo('cadastro: o mesmo e-mail devolve o link', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, nome: 'Rsteste Maria Outra' });
    await passo('cadastro: mesmo nome, outro e-mail (código ganha número)', 'POST', `/venda/apps/${apps.v}/afiliados`, { ...cadastro, email: `rsteste-maria2-${marca}@exemplo.invalid`, documento: cpfDe(`5${marca.slice(-6)}02`) });
    await q(`update afiliados set ativo = false where lower(email) = $1`, [`rsteste-maria-${marca}@exemplo.invalid`]);
    await passo('cadastro: afiliado desativado', 'POST', `/venda/apps/${apps.v}/afiliados`, cadastro);

    // ---------- assinaturas de teste e checkout (só o que falha antes do Mercado Pago)
    const refAtiva = await ass('ativa', 'v', `rsteste-ativa-${marca}@exemplo.invalid`, 'ativa', { usuario: 'cliente', afiliado: afs.a0 });
    const refIni = await ass('ini', 'v', `rsteste-ini-${marca}@exemplo.invalid`, 'iniciada');
    await ass('pausa', 'v', `rsteste-pausa-${marca}@exemplo.invalid`, 'pausada');
    await ass('sem_mp', 'm', `rsteste-semmp-${marca}@exemplo.invalid`, 'ativa', { usuario: undefined });
    await q(`insert into assinatura_pagamentos (assinatura_id, mp_payment_id, valor, status, pago_em, afiliado_id, comissao_pct, comissao_valor) values ($1, $2, 49.90, 'approved', (now() at time zone 'utc'), $3, 10, 4.99), ($1, $4, 49.90, 'approved', (now() at time zone 'utc'), $3, 10, 4.99)`, [asss.ativa, `rsteste-p1-${marca}`, afs.a0, `rsteste-p2-${marca}`]);
    const emailOk = `rsteste-novo-${marca}@exemplo.invalid`;
    await passo('assinar: plano desligado', 'POST', `/venda/apps/${apps.s}/assinar`, { nome: 'Fulano', email: emailOk });
    await passo('assinar: app sem endereço', 'POST', `/venda/apps/${apps.x}/assinar`, { nome: 'Fulano', email: emailOk });
    await passo('assinar: nome curto', 'POST', `/venda/apps/${apps.v}/assinar`, { nome: 'F', email: emailOk });
    await passo('assinar: e-mail ruim', 'POST', `/venda/apps/${apps.v}/assinar`, { nome: 'Fulano', email: 'ruim' });
    await passo('assinar: e-mail que já assina', 'POST', `/venda/apps/${apps.v}/assinar`, { nome: 'Fulano', email: `RSTESTE-ativa-${marca}@exemplo.invalid` });
    await passo('assinar: e-mail com conta criada à mão', 'POST', `/venda/apps/${apps.v}/assinar`, { nome: 'Fulano', email: `rsteste-conta-${marca}@exemplo.invalid` });
    await passo('assinar por módulo: sem módulo', 'POST', `/venda/apps/${apps.m}/assinar`, { nome: 'Fulano', email: emailOk, modulos: [] });
    await passo('assinar por módulo: módulo inexistente', 'POST', `/venda/apps/${apps.m}/assinar`, { nome: 'Fulano', email: emailOk, modulos: ['a', 'zzz'] });
    await passo('assinar por módulo: módulo desligado', 'POST', `/venda/apps/${apps.m}/assinar`, { nome: 'Fulano', email: emailOk, modulos: ['c'] });
    await passo('assinar: app ilegível', 'POST', '/venda/apps/abc/assinar', { nome: 'Fulano', email: emailOk });

    // ---------- volta do checkout e aviso
    await passo('confirmar: pedido inexistente', 'GET', '/venda/assinaturas/LH-0-inexistente');
    await passo('confirmar: ativa', 'GET', `/venda/assinaturas/${refAtiva}`);
    await passo('confirmar: iniciada sem registro no Mercado Pago', 'GET', `/venda/assinaturas/${refIni}`);
    await passo('aviso: sem id', 'POST', '/venda/webhook-mp', { type: 'payment' }, {});
    await passo('aviso: tipo desconhecido', 'POST', '/venda/webhook-mp', { type: 'outra_coisa', data: { id: '123' } }, {});
    await passo('aviso: pelo GET', 'GET', '/venda/webhook-mp?type=desconhecido&data.id=9', undefined, {});

    // ---------- chamadas de serviço do app vendido (só leitura e o que falha antes do Mercado Pago)
    const SERV: Cab = { 'x-api-key': CHAVE_SERVICO };
    await passo('serviço: sem chave', 'GET', `/venda/servico/apps/4/usuarios/${users.cliente}/plano`, undefined, {});
    await passo('serviço: chave de master não vale', 'GET', `/venda/servico/apps/4/usuarios/${users.cliente}/plano`, undefined, MESTRE);
    await passo('serviço: app sem chave de serviço', 'GET', `/venda/servico/apps/${apps.v}/usuarios/${users.cliente}/plano`, undefined, SERV);
    await passo('serviço: plano sem assinatura', 'GET', '/venda/servico/apps/4/usuarios/999999/plano', undefined, SERV);
    await passo('serviço: trocar com módulo inválido', 'POST', `/venda/servico/apps/4/usuarios/${users.cliente}/trocar`, { modulos: ['zzz'], ciclo: 'anual' }, SERV);
    await passo('serviço: cancelar sem assinatura ativa', 'POST', '/venda/servico/apps/4/usuarios/999999/cancelar', undefined, SERV);

    // ---------- ações do painel (as que não tocam o Mercado Pago)
    const painelCheio = await passo('painel: com assinantes e comissões', 'GET', `/admin/apps/${apps.v}/vendas`);
    painelCheio.afiliados.forEach((a: any, i: number) => { afs[`z${i}`] = a.id; });
    await passo('painel: cancelar inexistente', 'POST', '/admin/assinaturas/999999/cancelar');
    await passo('painel: cancelar sem registro no Mercado Pago', 'POST', `/admin/assinaturas/${asss.ativa}/cancelar`);
    await passo('painel: reenviar acesso de inexistente', 'POST', '/admin/assinaturas/999999/reenviar-acesso');
    await passo('painel: reenviar acesso de pausada', 'POST', `/admin/assinaturas/${asss.pausa}/reenviar-acesso`);
    await passo('painel: reenviar acesso de ativa', 'POST', `/admin/assinaturas/${asss.ativa}/reenviar-acesso`);
    await passo('painel: conferir sem credencial', 'POST', '/admin/assinaturas/conferir', undefined, {});
    await passo('painel: pagar comissões', 'POST', `/admin/afiliados/${afs.a0}/pagar-comissoes`);
    await passo('painel: pagar de novo', 'POST', `/admin/afiliados/${afs.a0}/pagar-comissoes`);
    await passo('painel: apagar afiliado com indicação', 'DELETE', `/admin/afiliados/${afs.a0}`);
    await passo('painel: apagar afiliado sem indicação', 'DELETE', `/admin/afiliados/${afs.a1}`);
    await passo('painel: apagar de novo', 'DELETE', `/admin/afiliados/${afs.a1}`);
    await passo('painel: depois', 'GET', `/admin/apps/${apps.v}/vendas`);

    // ---------- o que ficou no banco
    const nome = (id: number) => Object.entries(users).find(([, i]) => i === id)?.[0] ?? String(id);
    const linhas = async (rotuloDoBanco: string, sql: string, params: unknown[] = []) => {
        const r = (await q(sql, params)).map((x) => `${Object.values(x).map((v) => texto(String(v))).join('|')}`).sort();
        saida.push([`banco: ${rotuloDoBanco}`, 0, r]);
    };
    void nome;
    await linhas('planos', `select (select nome from aplicativos a where a.id = p.app_id) app, valor::float, comissao_padrao_pct::float, descricao, ativo from planos_app p where app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await linhas('afiliados', `select nome, coalesce(email,'-'), coalesce(chave_pix,'-'), codigo, coalesce(comissao_pct::text,'-'), ativo, origem, coalesce(telefone,'-'), (documento is not null) doc from afiliados where app_id in (select id from aplicativos where nome like 'rsteste-%')`);
    await linhas('assinaturas', `select nome, status, valor::float, coalesce(ciclo,'-'), coalesce(array_to_string(modulos, ','),'-'), (usuario_id is not null) usuario, (afiliado_id is not null) afiliado from assinaturas where email like 'rsteste-%'`);
    await linhas('pagamentos', `select mp_payment_id, valor::float, status, comissao_valor::float, (comissao_paga_em is not null) paga from assinatura_pagamentos where assinatura_id in (select id from assinaturas where email like 'rsteste-%')`);
    await linhas('contas', `select email, status from usuarios where email like 'rsteste-%'`);
}

main()
    .then(async () => { await limpar(); await pg.end(); console.log(JSON.stringify(saida.map(([n, st, r]) => [n, st, st === 0 ? r : ordenado(normalizar(r))]))); })
    .catch(async (e) => { console.error(e); await limpar().catch(() => undefined); await pg.end().catch(() => undefined); process.exit(1); });
