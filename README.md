# SGP-X

SGP-X é um gerador local de prompts. Você descreve uma ideia e o sistema devolve um pacote de prompts prontos para copiar e colar em outra IA. Ele não executa a tarefa pedida: não cria a landing page, o curso ou o código. Ele escreve as instruções para que outra IA faça isso com clareza.

O painel roda nesta máquina, em `http://127.0.0.1:8088`. Não há login, não há limite diário e o padrão é o Llama.cpp local, sem custo de API. Gemini e DeepSeek existem só como opção.

## O que você recebe

Cada geração vira um ou mais segmentos. Cada segmento é um prompt independente, com estes nove blocos:

1. Papel
2. Contexto
3. Tarefa
4. Requisitos
5. Passo a passo
6. Formato de saída
7. Exemplo
8. Critérios de qualidade
9. Armadilhas

Depois da escrita, o próprio programa confere a estrutura. Doze regras em Rust (`R01` a `R12`) verificam se os blocos existem, se o texto é específico do seu projeto, se o passo a passo tem etapas de verdade e se o prompt continua sendo uma instrução, em vez de tentar entregar o trabalho final. Se um segmento fica fraco, o sistema tenta corrigir só esse segmento.

## As telas

O menu da esquerda é o mesmo em todo o painel: Dashboard, Novo Prompt, Histórico e Configurações.

### Dashboard

Mostra quantos projetos existem, a nota média, o uso de tokens, qual IA está respondendo e o que está em andamento. A lista de baixo leva direto ao resultado de cada geração.

![Dashboard do SGP-X, com notas, gráficos e a fila de gerações](docs/imagens/painel-dashboard.png)

### Novo Prompt

É a tela de trabalho. Dá para partir de um exemplo ou escrever título e contexto com as próprias palavras. O campo de contexto aceita um assistente de quatro perguntas: para quem é, qual o resultado, em que formato e o que não pode aparecer.

![Formulário de novo prompt, com exemplos, provedor e modelo](docs/imagens/painel-novo-prompt.png)

### Histórico

Guarda cada tentativa no PostgreSQL, com nota e estado: pronta, gerando, falhou ou interrompida.

![Histórico de projetos gerados](docs/imagens/painel-historico.png)

### Resultado

Abre o pacote pronto. Cada segmento mostra a nota, as variáveis editáveis e os botões para copiar, refinar ou marcar se o texto foi útil. No fim dá para exportar Markdown, JSON, PDF ou o kit em ZIP.

![Resultado de uma geração, com nota, segmentos e exportação](docs/imagens/painel-resultado.png)

### Configurações

Define o provedor padrão, o endereço do Llama.cpp, o modelo preferido e as regras que valem para todas as gerações. As chaves de Gemini e DeepSeek ficam escondidas nesta seção e são opcionais.

![Configurações do motor local e das doze regras](docs/imagens/painel-configuracoes.png)

## O que fazer

1. Copie `.env.example` para `.env` e troque `SENHA` pela senha do usuário `postgres`.
2. Crie o banco, se ele ainda não existir:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\setup-db.ps1
```

3. Abra o sistema com dois cliques em `abrir.bat`.
   - A opção **1** abre uma janela na frente. Fechar essa janela encerra o SGP-X.
   - A opção **2** abre a janela minimizada. Ela continua na barra de tarefas.
4. No navegador, entre em `http://127.0.0.1:8088`.
5. Em **Novo Prompt**, preencha o título e o contexto. Escolha o provedor e um modelo que já tenha respondido ao teste curto.
6. Clique em **Gerar Prompts de Alta Qualidade**.
7. Na página do resultado, copie o segmento ou exporte o pacote.
8. Para encerrar, feche a janela do SGP-X ou dê dois cliques em `fechar.bat`.

Se o executável ainda não foi compilado, `abrir.bat` roda `cargo build` antes de abrir. Quem prefere o terminal pode usar `cargo run` na pasta do projeto. O servidor escuta só em `127.0.0.1:8088`.

Enquanto uma geração está em andamento, a página do resultado oferece **Pausar** e **Parar**. Pausar libera o modelo local e permite retomar. Parar cancela aquela geração.

## Como a geração acontece

O trabalho passa por três etapas:

1. **Planejar.** O modelo separa a ideia em segmentos, cada um com um escopo próprio e uma lista do que aquele segmento não deve cobrir.
2. **Escrever.** Cada segmento é escrito numa chamada focada, em Markdown, com os nove blocos.
3. **Auditar e corrigir.** As doze regras conferem o texto. O que falha volta para uma correção só daquele segmento. O que já passou permanece.

As doze regras olham, em resumo, para estrutura, densidade, clareza, restrições, passo a passo, critérios, armadilhas, o limite de não executar a tarefa, a ligação com o seu contexto, variáveis nomeadas, sobreposição entre segmentos e cuidado em temas sensíveis.

Um modelo local só entra na lista de uso depois de responder um teste curto. Modelos que não responderam aparecem bloqueados.

## O que precisa estar na máquina

- Windows com [Rust](https://rustup.rs/) instalado, para compilar o programa.
- PostgreSQL local, com um usuário que consiga criar o banco `sgpx`. O script de preparação procura o `psql` do PostgreSQL 18.
- Llama.cpp em modo compatível com a API OpenAI, se quiser gerar sem chave paga. O programa procura, nesta ordem, `http://127.0.0.1:8081/v1`, a porta `8085` e a porta `8090`.

Gemini e DeepSeek só são necessários se você quiser usá-los. As chaves entram em **Configurações** ou nas variáveis `GEMINI_API_KEY` e `DEEPSEEK_API_KEY` do `.env`.

## Onde está cada parte

| Pasta ou arquivo | Função |
| --- | --- |
| `src/` | Servidor, clientes de IA, regras, auditoria e exportação |
| `static/` | Painel em HTML, CSS e JavaScript |
| `migrations/` | Tabelas do PostgreSQL |
| `scripts/setup-db.ps1` | Cria o banco `sgpx` se ele não existir |
| `abrir.bat` e `fechar.bat` | Abre e fecha o programa |
| `assets/fonts/` | Fontes DejaVu usadas na exportação em PDF |
| `.env` | Configuração local. Este arquivo não vai para o GitHub |

## O que fica fora do GitHub

O `.gitignore` deixa de fora o `.env`, a pasta `target` e os PDFs gerados. A senha do banco e as chaves de API permanecem só na sua máquina.
