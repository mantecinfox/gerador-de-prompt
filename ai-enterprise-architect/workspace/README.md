# Workspace de Geração (`workspace/`)

Este diretório recebe o código-fonte das aplicações, APIs, sites e sistemas SaaS gerados sob a governança do **AI Enterprise Architect**.

## Fluxo de Trabalho Recomendado
1. Verifique a tarefa atual em `../memory/CURRENT_SPRINT.json`.
2. Gere ou atualize os módulos dentro de `workspace/<nome-do-servico>/`.
3. Rode a auditoria determinística de segurança e criptografia:
   ```bash
   python ../scripts/validate_security.py .
   ```
4. Compacte o estado da sessão para o próximo turno do `llama.cpp`:
   ```bash
   python ../scripts/context_compactor.py
   ```
