// Ponte para o roteiro de tela: reexporta o `cripto.ts` ORIGINAL (a referência) para o teste cifrar e abrir cofres do lado TypeScript.
// O roteiro empacota este arquivo com o esbuild (precisa de @noble/hashes e @noble/ciphers em NOBLE_PATH, ver ui-rs-cofre.ts).
export * from '../../apps/ui/src/features/cofre/cripto';
export * from '../../apps/ui/src/features/cofre/compartilhar';
export { novoParDoAparelho } from '../../apps/ui/src/features/cofre/pareamento';
