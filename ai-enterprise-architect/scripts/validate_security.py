#!/usr/bin/env python3
"""
validate_security.py — Auditoria determinística de segredos, SQL Injection,
criptografia fraca e isolamento RLS. Emite saída 100% compatível com schemas/crypto_audit.gbnf.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from typing import Any

SCAN_EXTENSIONS = {
    ".rs", ".py", ".ts", ".tsx", ".js", ".jsx", ".go", ".java", ".cs",
    ".sql", ".env", ".toml", ".yaml", ".yml", ".json", ".sh", ".ps1",
}
SKIP_DIRS = {"target", "node_modules", ".git", "__pycache__", "dist", "build"}

RULES: list[tuple[str, str, str, re.Pattern[str], str]] = [
    (
        "CRITICAL",
        "CWE-798",
        "Possível chave privada ou segredo hardcoded no código-fonte.",
        re.compile(
            r"(-----BEGIN (?:RSA |EC |OPENSSH |PRIVATE )?KEY-----|"
            r"(?:api_key|secret_key|jwt_secret|private_key|password)\s*[:=]\s*['\"][A-Za-z0-9_\-+/=]{16,}['\"])",
            re.IGNORECASE,
        ),
        "Carregue segredos exclusivamente via variáveis de ambiente ou KMS e limpe o histórico.",
    ),
    (
        "HIGH",
        "CWE-327",
        "Uso de primitiva criptográfica obsoleta ou insegura (MD5, SHA-1, DES, RC4 ou modo ECB).",
        re.compile(
            r"\b(md5|sha1|des_ede|rc4|aes[-_]?128[-_]?ecb|aes[-_]?256[-_]?ecb|CipherMode\.ECB)\b",
            re.IGNORECASE,
        ),
        "Substitua por AEAD autenticado (AES-256-GCM ou ChaCha20-Poly1305) e SHA-256/SHA-3 ou Argon2id.",
    ),
    (
        "HIGH",
        "CWE-338",
        "Gerador pseudoaleatório não criptográfico usado em contexto potencialmente sensível.",
        re.compile(r"\b(Math\.random\s*\(|random\.random\s*\(|rand::random_weak)\b"),
        "Use CSPRNG do sistema operacional (OsRng, secrets.token_bytes, crypto.getRandomValues).",
    ),
    (
        "CRITICAL",
        "CWE-89",
        "Possível SQL Injection por interpolação direta de string em query SQL.",
        re.compile(
            r"(?:SELECT|INSERT|UPDATE|DELETE)\s+[^\n;]{0,80}(?:\+\s*[a-zA-Z_]|f['\"][^'\"]*\{|\$\{[a-zA-Z0-9_.]+\})",
            re.IGNORECASE,
        ),
        "Use sempre queries parametrizadas ($1, $2 / prepared statements) e nunca concatene entrada.",
    ),
    (
        "MEDIUM",
        "CWE-916",
        "Hash de senha fraco sem Argon2id (ex.: bcrypt legado com custo baixo ou SHA direto em senha).",
        re.compile(r"sha256\s*\(\s*password", re.IGNORECASE),
        "Utilize Argon2id (memória >= 64 MiB, iterações >= 3, paralelismo >= 4) com salt aleatório único.",
    ),
]


def scan_path(root: Path) -> dict[str, Any]:
    findings: list[dict[str, str]] = []
    saw_weak_crypto = False
    saw_bad_kdf = False
    saw_secret = False
    saw_sqli = False
    rls_verified = True

    files_to_scan: list[Path] = []
    if root.is_file():
        files_to_scan.append(root)
    elif root.exists():
        for p in root.rglob("*"):
            if any(part in SKIP_DIRS for part in p.parts):
                continue
            if p.is_file() and (p.suffix.lower() in SCAN_EXTENSIONS or p.name == ".env"):
                if p.name == ".env.example":
                    continue
                files_to_scan.append(p)

    for file_path in files_to_scan:
        try:
            content = file_path.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue

        rel_name = str(file_path)
        for severity, cwe, issue, pattern, remediation in RULES:
            if pattern.search(content):
                findings.append(
                    {
                        "severity": severity,
                        "cwe": cwe,
                        "file": rel_name,
                        "issue": issue,
                        "remediation": remediation,
                    }
                )
                if cwe == "CWE-798":
                    saw_secret = True
                elif cwe == "CWE-327":
                    saw_weak_crypto = True
                elif cwe == "CWE-916":
                    saw_bad_kdf = True
                elif cwe == "CWE-89":
                    saw_sqli = True

        # Se for migration/schema multi-tenant com tenant_id, verifica presença de RLS
        if file_path.suffix.lower() == ".sql" and "tenant_id" in content.lower():
            if "enable row level security" not in content.lower():
                rls_verified = False
                findings.append(
                    {
                        "severity": "HIGH",
                        "cwe": "CWE-284",
                        "file": rel_name,
                        "issue": "Tabela multi-tenant com tenant_id sem ENABLE ROW LEVEL SECURITY.",
                        "remediation": "Adicione ALTER TABLE <tabela> ENABLE ROW LEVEL SECURITY e FORCE ROW LEVEL SECURITY.",
                    }
                )

    severities = {f["severity"] for f in findings}
    if "CRITICAL" in severities:
        verdict, risk_level, approved = "BLOCK", "CRITICAL", False
    elif "HIGH" in severities:
        verdict, risk_level, approved = "BLOCK", "HIGH", False
    elif "MEDIUM" in severities:
        verdict, risk_level, approved = "WARN", "MEDIUM", True
    else:
        verdict, risk_level, approved = "PASS", "LOW", True

    next_action = (
        "Nenhuma violação crítica detectada; liberado para commit/avanço de sprint."
        if approved and not findings
        else f"Corrigir {len(findings)} achado(s) antes de avançar para produção."
    )

    return {
        "verdict": verdict,
        "risk_level": risk_level,
        "approved": approved,
        "crypto_compliance": {
            "aead_enforced": not saw_weak_crypto,
            "kdf_argon2id": not saw_bad_kdf,
            "zero_hardcoded_secrets": not saw_secret,
            "parameterized_sql": not saw_sqli,
            "rls_verified": rls_verified,
        },
        "findings": findings,
        "next_action": next_action,
    }


def main() -> int:
    target = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent / "workspace"
    report = scan_path(target)
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return 0 if report["approved"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
