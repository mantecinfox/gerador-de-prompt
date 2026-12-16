# SGP-X — Correções e validação

## Comportamento implementado

- Inferência local serializada por chamada, incluindo probes, geração e refinamento. Pausar uma tarefa não descarrega o modelo de outras tarefas.
- Cancelamento também durante a leitura do corpo HTTP. Timeout libera a fila.
- Saídas locais truncadas recebem uma regeneração compacta; persistindo o truncamento, são rejeitadas. A validação permanece ativa após fallback de JSON estrito.
- Contagem explícita de segmentos respeitada após duas tentativas de planejamento, com plano determinístico de fallback e nomes/fronteiras distintos.
- Auditoria semântica individual por segmento; ausência ou resposta inválida é registrada como `deterministic_only`.
- Aprovação exige auditoria determinística aprovada e nota mínima 7,2 (normal) ou 7,6 (estrita). Relatório sinaliza pendências e auditoria semântica incompleta.
- R12 exige instrução de revisão profissional e proibição de inventar diagnósticos/dados/leis ou prometer resultados; palavras soltas não bastam. Regras personalizadas são verificadas também em domínio regulado e devem ser transcritas literalmente em REQUISITOS.
- Alterações de configurações são validadas e gravadas em transação.
- Progresso salvo em `generations.checkpoint_state` após planejamento, cada segmento e cada reparo aceito. Reinício pausa tarefas; Retomar reutiliza os segmentos salvos. Tentar novamente reinicia explicitamente a geração.
- Refinamento local usa Markdown puro; alterações e histórico são transacionais, com rejeição de edição concorrente desatualizada.
- 40 categorias novas em `static/sectors.json`, com busca na interface, API `/api/sectors`, dados a confirmar, entregáveis e restrições específicas. As seis categorias originais permanecem disponíveis.

## Acesso

O endereço padrão continua `127.0.0.1:8088`. Para exigir autenticação, configure `SGPX_ACCESS_TOKEN` com ao menos 32 caracteres no ambiente. O navegador usa `/login`; clientes de API podem enviar `Authorization: Bearer ...`.

Bind fora de loopback exige token. Para uso em rede, disponibilize HTTPS por proxy; o cookie é Secure por padrão nesse caso. `SGPX_COOKIE_SECURE=false` destina-se somente a ambientes de teste locais controlados. Cookies de sessão são HttpOnly, SameSite=Strict, aleatórios, expiram no servidor em oito horas e são invalidados no reinício. Nenhuma chave paga é necessária.

## Banco

A migração `005_checkpoints.sql` é aplicada automaticamente na próxima inicialização. Faça backup do banco antes de atualizar o executável usado diariamente. Os testes usam bancos temporários próprios e nunca leem `DATABASE_URL` do aplicativo.

## Testes

Os 20 cenários adicionais ficam em `tests/high_complexity.rs`, compilados no módulo de testes da biblioteca para permitir testar enquanto o executável do aplicativo está aberto no Windows.

Executar testes sem PostgreSQL:

```text
cargo test
```

Os cenários 13–20 exigem um PostgreSQL de testes explicitamente selecionado por `SGPX_TEST_DATABASE_URL`, com permissão de criar e excluir bancos. Não use a instância de produção. O comando completo é:

```text
cargo test --lib -- --include-ignored --test-threads=1
```

| Nº | Cenário |
|---|---|
| 01 | Oito chamadas locais simultâneas, JSON e Markdown, com concorrência máxima de um |
| 02 | Cancelamento na fila sem enviar requisição ao modelo |
| 03 | Pausa não interrompe inferência de outra tarefa |
| 04 | Truncamento, regeneração compacta e contabilização de tokens |
| 05 | Truncamento persistente rejeitado com tentativas limitadas |
| 06 | JSON estrito recusado seguido de truncamento |
| 07 | Timeout libera a fila para a próxima requisição |
| 08 | API/arquivos protegidos, cookie forjado e bind inseguro |
| 09 | Login, cookie seguro e acesso autenticado |
| 10 | Integridade, inferência e orientações dos 40 setores |
| 11 | Salvaguardas multilíngues e tentativas de satisfazer R12 por palavras soltas |
| 12 | Nota inflada não aprova falhas críticas; regras extras e limiares |
| 13 | Configurações inválidas não provocam gravação parcial |
| 14 | Plano insuficiente termina com oito segmentos distintos |
| 15 | Retomada não reconstrói segmento já salvo |
| 16 | Tarefa pausada convive com outra geração e pode retomar |
| 17 | Reinício mantém checkpoint e pausa tarefas |
| 18 | Modelo previamente reprovado recebe novo probe |
| 19 | Reparo cirúrgico preserva irmão aprovado e informa fallback semântico |
| 20 | Geração, refinamento, persistência, quatro exportações e contrato de retry |

## Limites da validação

Os servidores de inferência dos testes são simulados para reproduzir respostas e falhas de forma determinística. Aprovação automatizada não certifica a qualidade editorial dos prompts de um modelo GGUF real. A validação operacional final deve incluir uma geração com o modelo local efetivamente usado no PC.

## Resultado registrado em 16/12/2026

- Suíte completa: **39 aprovados, zero falhas, zero ignorados**.
- Inclui os **20 cenários novos**, com os oito testes de persistência executados em PostgreSQL 18 de teste, em bancos temporários separados.
- A primeira execução encontrou nomes de categorias sem correspondência na inferência; o catálogo e a normalização foram corrigidos e a matriz dos 40 setores passou.
- As tentativas iniciais de banco entre sessões falharam por conectividade do ambiente. A execução final iniciou PostgreSQL e testes na mesma sessão, concluindo todos os cenários; o banco de testes foi desligado em seguida.
- Servidor de modelo simulado via HTTP local; não foram consumidas APIs pagas nem alterado o banco do aplicativo.
- Recompilar e reiniciar o aplicativo é necessário para carregar as rotas e páginas embutidas atualizadas.
