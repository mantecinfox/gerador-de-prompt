---
name: 02-military-crypto-sec
description: Criptografia AEAD moderna, Argon2id, KMS Envelope Encryption, Zero-Trust, assinaturas Ed25519 e blindagem OWASP ASVS Nível 3.
---

# Skill 02 — Military Crypto & Zero-Trust Security

## 1. Padrões Criptográficos Inegociáveis
1. **Cifragem Autenticada (AEAD)**:
   - Usar exclusivamente `AES-256-GCM` (com AES-NI) ou `XChaCha20-Poly1305` / `ChaCha20-Poly1305`.
   - Nonce/IV **jamais reutilizado**: gerado via CSPRNG do SO a cada operação e armazenado junto ao ciphertext.
   - Vincular **AAD (Associated Authenticated Data)** com `tenant_id` + `record_id` + `field_name` para impedir ataques de transplante de ciphertext (*confused deputy*) entre tenants ou colunas!
2. **Envelope Encryption (KMS / KEK -> DEK)**:
   - Nunca cifrar grandes volumes direto na chave mestre. Gere uma **DEK** de 256 bits por tenant/recurso, cifre a DEK com a **KEK** gerenciada pelo KMS e zere a DEK em memória (`zeroize`) logo após o uso.
3. **Senhas & Derivação de Chaves (KDF)**:
   - Senhas humanas: `Argon2id` (`memory >= 65536 KiB`, `iterations >= 3`, `parallelism >= 4`, salt CSPRNG >= 16 bytes).
   - Derivação a partir de entropia alta: `HKDF-SHA-256` ou `BLAKE3 derive_key` com contexto explícito de domínio.
   - Comparação de MACs/hashes/tokens sempre em **tempo constante** (`subtle::ConstantTimeEq` / `hmac.compare_digest`).
4. **Zero-Trust Auth & Sessões**:
   - Access tokens curtos (`<= 15 min`) assinados com `Ed25519` (ou `ES384`), validando `alg` fixo (proibir `alg: none` ou confusão RSA/HMAC), `iss`, `aud`, `exp` e `nbf`.
   - Refresh tokens opacos de 256 bits armazenados apenas como hash `SHA-256` no banco, com rotação a cada uso e revogação de toda a família em caso de reuso.

## 2. Proibições Críticas (Bloqueio Automático)
- ❌ `MD5`, `SHA-1`, `DES`, `3DES`, `RC4`, `AES-ECB`, `AES-CBC` sem HMAC encrypt-then-MAC, RSA `< 3072` ou PKCS#1 v1.5.
- ❌ Chaves, IVs, salts ou peppers hardcoded em código, testes ou migrations.
- ❌ Busca por igualdade em PII em texto claro -> ✅ Usar **Blind Index** (`HMAC-SHA-256` com chave dedicada separada da DEK).
