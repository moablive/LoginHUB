/** Semente do ambiente de teste: aplicativos e categoria criados pela API (chave master), para as telas terem o que listar. */
export async function semear(tela: string, chave: string) {
    const cab = { 'content-type': 'application/json', 'x-api-key': chave, 'x-real-ip': '10.251.0.1' };
    const existentes = (await (await fetch(`${tela}/api/admin/apps`, { headers: cab })).json()) as any[];
    if (existentes.length >= 4) return existentes;
    const cat = await fetch(`${tela}/api/admin/categorias`, { method: 'POST', headers: cab, body: JSON.stringify({ nome: 'ORGANIZAÇÃO TESTE' }) });
    const categoria = cat.status < 300 ? ((await cat.json()) as any).id : null;
    for (const nome of ['Sul Alimentos Teste', 'Astral Teste', 'Moving Teste', 'Outro Teste']) {
        await fetch(`${tela}/api/admin/apps`, { method: 'POST', headers: cab, body: JSON.stringify({ nome, documento: '12345678000190', email: `${nome.split(' ')[0].toLowerCase()}@exemplo.invalid`, telefone: '(51) 99999-0000', categoria_id: categoria }) });
    }
    return (await (await fetch(`${tela}/api/admin/apps`, { headers: cab })).json()) as any[];
}
export const BANCO = process.env.BANCO_TESTE ?? 'login_hub_teste';
