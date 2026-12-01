# Adicionar provedor

Como pôr uma ferramenta de IA nova no QuotaDesk: o que é preciso, o passo a passo e o que aparece enquanto ela ainda não tem arte.

## Não programa?

Abra uma [issue no GitHub](https://github.com/srbunnie/QuotaDesk/issues) com o nome da ferramenta e um link de onde ela mostra o uso ou os limites (uma página da conta, um comando, uma API). Isso basta para alguém do projeto avaliar.

## Passo a passo

O roteiro completo, com as regras do projeto e a arquitetura do app desktop (`apps/desktop` em Tauri 2 + Rust), está no **[AGENTS.md](https://github.com/srbunnie/QuotaDesk/blob/main/AGENTS.md#tutorial-adicionar-uma-ferramenta)** e em [Desenvolver](develop.md). Codex, Cursor e outros agentes de código leem o `AGENTS.md` sozinhos; o Claude Code o recebe pelo `CLAUDE.md`.

Cada ferramenta é um **provedor** com três partes: um leitor em Rust (`apps/desktop/src-tauri/src/`), o registro na interface (`apps/desktop/ui/loft.js`) e a arte opcional (sala no escritório + personagem com poses). As etapas:

1. Descobrir de onde vem a cota ou o consumo local/oficial.
2. Escrever o leitor somente leitura (seguindo as regras estritas de privacidade de [Privacidade e segurança](privacy.md)).
3. Registrar o provedor na UI e no catálogo de conexões.
4. Criar a sala no escritório.
5. Criar o personagem.
6. Validar com `test-windows.ps1`, `npm run test:ui`, `scripts/scan-leaks.ps1 -All` e documentar (`connect-<id>.md` nos dois idiomas).

Sem um gerador de imagens, faça só as etapas 1, 2, 3 e 6 (modo **só leitor**). O card, a bandeja, a barra lateral e o mini monitor funcionam normalmente, e o escritório põe a ferramenta numa **sala provisória** com personagem emprestado. A arte própria pode vir depois, em outro PR.

A skill [`skills/add-provider`](https://github.com/srbunnie/QuotaDesk/blob/main/skills/add-provider/SKILL.md) traz os prompts de arte, as regras de chroma-key e os scripts que recortam, alinham e validam os sprites e spritesheets:

```bash
python skills/add-provider/scripts/add_room.py --id cursor --room cursor-room.png --seat 182
python skills/add-provider/scripts/cut_poses.py --id cursor --sheet cursor-sheet.png --sheet2 cursor-sheet2.png
python skills/add-provider/scripts/validate_assets.py
```

Para usar no Claude Code, copie a pasta para `.claude/skills/` (ou `~/.claude/skills/`) e peça "adicione o Cursor ao QuotaDesk".

Ao adicionar uma ferramenta, crie também a página `connect-<id>` desta documentação nos dois idiomas: o menu do card abre `docs/connect-<id>.html` quando a ferramenta não tem dados.

## Sala provisória

Uma ferramenta sem sala e personagem próprios não fica de fora do escritório. Ela ganha uma sala própria com arte provisória, enquanto o card, a barra na borda e os avisos funcionam igual às outras. Quando a arte própria ficar pronta, basta adicioná-la e rodar `npm run prepare-assets`.
