# Sobre o Flint / About Flint

**Flint** (`Flint-VI`) é uma camada de compatibilidade e tradução para rodar o título de Xbox Series nativamente no Windows e no Linux (via Proton/vkd3d-proton), com tema visual roxo (`flint`) e o emblema **V** mantido em roxo.

Pastas de dados (`~/.local/share/larp` no Linux e `data/` no Windows) e o prefixo Wine/Proton permanecem inalterados para preservar saves, caches de shader e configurações existentes.

---

## Créditos e Licença (GPL-3.0-or-later)

O Flint é software livre distribuído sob a **GNU General Public License v3.0 ou posterior (`GPL-3.0-or-later`)** (veja [LICENSE](LICENSE)) e deriva diretamente dos projetos abaixo, mantendo todos os avisos de direitos autorais e créditos originais:

- **VODKA (`skuza-oss/vodka`, v0.8.1)** — base do motor v0.5, overlay F10, pipeline paralelo, compactação de VRAM e sistema de temas (`GPL-3.0-or-later`).
- **LARP (`larpcity/larp`)** — arquitetura original de tradução HLE, GPU e shaders sobre a qual o Flint-VI v0.4.5.1 e o VODKA foram construídos (`GPL-3.0-or-later`).
- **vodka-rdna (`VGLALALA/vodka-rdna`)** — referência de ajustes e diagnósticos para GPUs AMD RDNA / RADV (`GPL-3.0-or-later`).
- **VI-Ultrawide (`outcome`)** — patches de proporção ultrawide e resoluções arbitrárias integrados em `crates/larp-ultrawide` (veja `crates/larp-ultrawide/CREDITS.txt`).

Para avisos de componentes binários opcionais de terceiros (AMD FidelityFX/FSR, Intel XeSS, SDL3 e runtimes baixados sob demanda), consulte [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
