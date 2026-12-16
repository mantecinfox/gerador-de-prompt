#!/usr/bin/env python3
"""
context_compactor.py — Compacta o estado vivo de memory/ (ADRs, Sprint atual e tabelas SQL)
em um resumo enxuto (< 1.200 tokens) em memory/BOOT_CONTEXT.md para continuidade entre
sessões no llama.cpp sem estourar a janela de contexto.
"""

from __future__ import annotations

import json
import re
from datetime import datetime, timezone
from pathlib import Path


def extract_adr_titles(adr_text: str) -> list[str]:
    titles: list[str] = []
    for line in adr_text.splitlines():
        if line.startswith("## ADR-"):
            titles.append(line.replace("## ", "").strip())
    return titles


def extract_sql_tables(sql_text: str) -> list[str]:
    pattern = re.compile(r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([a-zA-Z0-9_.]+)", re.IGNORECASE)
    return pattern.findall(sql_text)


def compact(base_dir: Path) -> Path:
    memory_dir = base_dir / "memory"
    adr_path = memory_dir / "ARCHITECTURE_DECISIONS.md"
    sprint_path = memory_dir / "CURRENT_SPRINT.json"
    schema_path = memory_dir / "SCHEMA_SNAPSHOT.sql"
    out_path = memory_dir / "BOOT_CONTEXT.md"

    adrs = extract_adr_titles(adr_path.read_text(encoding="utf-8")) if adr_path.exists() else []
    tables = extract_sql_tables(schema_path.read_text(encoding="utf-8")) if schema_path.exists() else []
    rls_count = (
        schema_path.read_text(encoding="utf-8").upper().count("ENABLE ROW LEVEL SECURITY")
        if schema_path.exists()
        else 0
    )

    sprint: dict = {}
    if sprint_path.exists():
        sprint = json.loads(sprint_path.read_text(encoding="utf-8"))

    active = sprint.get("active_task") or {}
    gate = sprint.get("security_gate") or {}
    stamp = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")

    lines = [
        "# BOOT_CONTEXT — Resumo Compactado de Sessão (< 1.200 tokens)",
        f"- **Gerado em**: `{stamp}`",
        f"- **Projeto**: {sprint.get('project_name', 'N/A')} (`{sprint.get('sprint_id', 'SPRINT-001')}`)",
        f"- **Status**: `{sprint.get('status', 'ready')}` | **Gate de Segurança**: `{gate.get('verdict', 'PENDING')}`",
        "",
        "## Tarefa Ativa",
        f"- **ID**: `{active.get('id', 'NONE')}` — {active.get('title', 'Sem tarefa ativa')}",
        f"- **Skills para carregar**: {', '.join(f'`{s}`' for s in active.get('assigned_skills', [])) or 'nenhuma'}",
        f"- **Arquivos bloqueados**: {', '.join(f'`{f}`' for f in sprint.get('locked_files', [])) or 'nenhum'}",
        f"- **Próximo passo imediato**: {sprint.get('next_step', 'N/A')}",
        "",
        "## Critérios de Aceite Atuais",
    ]
    for crit in active.get("acceptance_criteria", []):
        lines.append(f"- [ ] {crit}")

    lines.extend(
        [
            "",
            "## ADRs Vigentes (Imutáveis)",
            *(f"- {title}" for title in (adrs or ["Nenhum ADR registrado"])),
            "",
            "## Snapshot do Banco de Dados",
            f"- **Tabelas mapeadas ({len(tables)})**: {', '.join(f'`{t}`' for t in tables) or 'nenhuma'}",
            f"- **Tabelas com RLS habilitado**: {rls_count}",
        ]
    )

    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return out_path


if __name__ == "__main__":
    root = Path(__file__).resolve().parent.parent
    target = compact(root)
    print(f"[context_compactor] Estado compactado salvo em: {target}")
