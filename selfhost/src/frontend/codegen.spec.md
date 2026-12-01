# Self-hosting codegen — especificação da etapa atual

Este documento define o que já existe e o que ainda falta para transformar o
lowering atual em um codegen executável. O ponto de integração é
[`codegen.nova`](./codegen.nova), consumindo a HIR produzida por
[`lowering.nova`](./lowering.nova).

## Estado atual

O pipeline já executa:

```text
AST → resolver → typecheck → lowering → codegen
```

O lowering atual fornece:

- `LoweredFunction` com nome, parâmetros, statements e corpo HIR;
- `LoweredStatement` com kind, filhos e `expression_ids`;
- `LoweredExpression` com kind, `SemanticType`, operandos e detalhe textual;
- arena de expressões com IDs estáveis durante uma execução do lowering;
- `Display` para os tipos intermediários.

O codegen atual fornece:

- `InstructionKind` para funções, statements e expressões;
- `Instruction` com função, índice de statement, índice de expressão,
  operandos e detalhe;
- `CodegenResult` com saída textual e arena de instruções;
- renderização textual para inspeção durante o bootstrap.

A saída atual é diagnóstica. Ela ainda não é bytecode, LLVM IR nem código
executável.

## Progresso de implementação

### Fase A — Estrutura

Concluída na primeira iteração do codegen estrutural:

- `FunctionId`, `ValueId` e `BlockId` foram introduzidos como identificadores
  semânticos estáveis sobre `Size`.
- Cada `LoweredFunction` possui seu próprio conjunto ordenado de expressões.
- A emissão agora segue `begin_function → expressions → statements →
  end_function`.
- Cada instrução registra função, bloco, operandos e `result` opcional.
- Dependências são verificadas: o operando precisa existir na função e ter sido
  produzido antes do valor consumidor.
- Referências de statements para expressões de outra função são rejeitadas.
- A saída textual inclui IDs estruturais apenas para inspeção determinística.

Ainda pendente nesta fase: trocar `Size` por wrappers nominalmente distintos
quando o sistema de tipos do selfhost suportar essa forma sem conversões
implícitas.

### Fase B — Tipos

Em andamento:

- `TypeCheckResult` agora exporta `expression_types` em ordem de arena.
- O lowering recebe essa arena e propaga tipos conhecidos para valores
  literais, casts e operações booleanas/arithmetic simples.
- O codegen copia o tipo semântico para cada instrução que produz valor.
- O renderer inclui o tipo somente como dado de debug; a estrutura continua
  sendo os campos do `Instruction`.

Ainda pendente: resolver tipos de variáveis, chamadas, acessos e agregados
através de símbolos compartilhados com o resolver/typechecker.

Também foi adicionada a tabela `FunctionSymbol` ao módulo emitido, com ID,
nome, aridade, tipos de parâmetros e tipo de retorno. A posição de origem
continua pendente porque `Function` ainda não carrega `Span` próprio.

### Fase C — Valores

Iniciada:

- `unary` deixou de ser emitido como `binary`.
- `call_indirect` possui uma instrução própria.
- acessos a campo e índice possuem instruções `field_load` e `index_load`.
- atribuições agora preservam o valor produzido como operando de `store`.

Demanda nova registrada: o alvo da atribuição ainda precisa ser preservado no
HIR (nome da variável, campo ou endereço), pois somente o valor da direita não
é suficiente para gerar um backend executável. Essa informação será adicionada
antes da emissão final de `store`.

Atualização: `LoweredStatement.assignment_target` agora preserva variáveis,
campos, dereferências, `break` e `continue`; a emissão textual de `store`
também carrega esse destino.

### Fase D — Controle

Iniciada:

- statements aninhados agora são percorridos pelo codegen;
- blocos recebem IDs derivados da posição estrutural da instrução;
- foram adicionados `block_start`, `block_end`, `branch_if`, `loop_start`,
  `break`, `continue` e `jump`;
- `break` e `continue` usam a pilha do loop mais interno;
- condições de `if`, `while`, `for`, `for_each` e `match` são preservadas como
  operandos da statement HIR.

Nova demanda registrada: o lowering atual concatena os corpos `then` e `else`
em um único vetor, portanto o codegen ainda não consegue distinguir o destino
do branch alternativo. Será necessário representar blocos nomeados ou uma
estrutura explícita de regiões antes de considerar a Fase D concluída.

Atualização: foi introduzido `LoweredStatementKind::ElseBranch`, preservando a
região alternativa como uma subárvore própria. O codegen agora emite um salto
para o fim do `then` e um bloco separado para o `else`.

Nova pendência: os labels ainda são derivados da posição da instrução no vetor
de bytecode e não possuem uma tabela de destinos nomeados. O backend real deve
substituir esses IDs temporários por labels resolvidos durante o patch final.

Atualização: `CodegenResult.labels` agora registra os labels de início, fim e
entrada de loop com seus `BlockId` e índices de instrução. A tabela é construída
após a emissão estrutural e permanece separada do renderer.

Nova demanda: os saltos ainda carregam o destino como texto simbólico (`end_if`
ou o nome do controle). Antes do backend executável, eles precisam receber um
`LabelId`/`target` estrutural e passar por uma etapa de resolução que rejeite
labels inexistentes.

Atualização: `ControlTarget` e `CodegenResult.control_targets` agora formam a
tabela estrutural de destinos. `jump`, `break` e `continue` são resolvidos
contra os labels coletados; labels inexistentes geram erro e tornam o módulo
inválido.

Nova pendência: `ControlTarget` ainda mantém o nome textual junto do
`BlockId` para facilitar diagnóstico. O backend final deve eliminar essa
dependência textual e usar exclusivamente um `LabelId` nominal.

Atualização: `LabelId` foi introduzido e cada `Label`/`ControlTarget` agora
possui identidade estrutural própria. O nome textual permanece apenas para
diagnóstico. `CodegenResult.render_labels()` fornece uma serialização
determinística da tabela para testes golden.

Atualização: a coleta de labels agora atribui IDs únicos pela ordem estrutural
de emissão, e a resolução de `ControlTarget` usa o `LabelId` da tabela em vez
de reutilizar o `BlockId`. A representação textual do label foi ampliada para
exibir sua identidade, permitindo testes golden verificarem a resolução.

Nova demanda registrada: `LabelId` ainda é um alias de `Size`, porque o
selfhost não oferece wrappers nominais leves para IDs. A validação estrutural
já está isolada, mas a separação de tipos deverá ser reforçada quando essa
capacidade estiver disponível.

Atualização: `LocalSymbol.id` passou a ser sequencial por função, não global
ao módulo. Ainda faltam tipo, mutabilidade e análise de inicialização vindos
do lowering/typechecker.

## Lacunas obrigatórias

### 1. Ordenação por função

As expressões não devem ser emitidas globalmente antes das funções. Cada
função precisa possuir uma sequência própria:

```text
begin_function
  expression instructions
  statement instructions
end_function
```

A ordem deve ser determinística e preservar dependências: uma expressão deve
ser emitida depois dos operandos que ela consome.

### 2. Identidade de função

Toda instrução deve carregar `function_id` ou uma referência estável à função.
O nome textual não deve ser a única identidade usada pelo backend.

Adicionar uma tabela de símbolos de funções contendo:

- nome fonte;
- ID da função;
- assinatura;
- quantidade de parâmetros;
- tipo de retorno;
- posição de origem.

### 3. Tipos semânticos

O typechecker precisa produzir tipos por expressão, e o lowering deve associar
esses tipos aos IDs HIR. `SemanticType::Unknown` só pode permanecer quando a
inferência realmente não for possível.

O codegen deve rejeitar, antes da emissão:

- operação binária com tipos incompatíveis;
- chamada com aridade incorreta;
- retorno incompatível;
- conversão sem regra definida;
- operandos ausentes ou IDs fora da arena.

### 4. Operandos reais

Os operandos precisam representar dependências, não apenas uma contagem.
Implementar validação de:

- ID existente;
- tipo esperado;
- ordem dos argumentos;
- uso único ou múltiplo;
- referência a função ou variável;
- ciclos inválidos na arena.

### 5. Instruções de valor

Especializar a emissão para:

- literais: `const`;
- variáveis: `load`;
- atribuições: `store`;
- operações unárias: `unary`;
- operações binárias: `binary`;
- chamadas: `call`;
- chamadas indiretas: `call_indirect`;
- acesso a campo: `field_load` e `field_store`;
- indexação: `index_load` e `index_store`;
- casts: `cast`;
- agregados: `aggregate`;
- retorno: `return`.

Cada instrução deve declarar os IDs de entrada e o ID do valor produzido,
quando houver.

### 6. Controle de fluxo

Branches e loops precisam de labels ou blocos básicos explícitos:

- `block_start`;
- `block_end`;
- `branch_if`;
- `jump`;
- `loop_start`;
- `break`;
- `continue`;
- `return`.

`break` e `continue` devem resolver o loop correto em estruturas aninhadas.

### 7. Locais e escopos

O codegen precisa manter uma tabela de locais por função:

- nome;
- slot ou ID local;
- tipo;
- mutabilidade;
- estado de inicialização.

Uma leitura antes da inicialização deve ser rejeitada. Atribuições devem
respeitar mutabilidade e tipo.

### 8. Representação de saída

Separar as três camadas:

1. `Instruction` — representação estrutural;
2. `CodegenResult` — módulo emitido;
3. renderer — texto para debug.

O renderer não pode ser usado como fonte de verdade do backend.

Adicionar um formato serializável determinístico para testes golden.

### 9. Erros do codegen

Criar um resultado fallible:

```rust
pub enum CodegenResult {
    Ok(CodegenModule),
    Err(Vec<Diagnostic>)
}
```

Enquanto a API atual usa uma classe de resultado, a mesma separação deve ser
mantida: erros estruturados, fase, mensagem e `Span`.

Não usar `panic` para erros normais de lowering ou emissão.

## Ordem recomendada de implementação

### Fase A — Estrutura

- Introduzir `FunctionId`, `LocalId`, `ValueId` e `BlockId`.
- Separar instruções por função.
- Adicionar `result: Option<ValueId>` às instruções.
- Validar IDs e operandos.

### Fase B — Tipos

- Expor tipos inferidos por expressão no typechecker.
- Anexar tipos aos valores HIR.
- Validar operações e chamadas antes do codegen.

### Fase C — Valores

- Emitir constantes;
- emitir loads/stores;
- emitir operações unárias/binárias;
- emitir casts;
- emitir chamadas e retornos.

### Fase D — Controle

- Construir blocos básicos;
- emitir branches e jumps;
- resolver `break`/`continue` aninhados;
- validar caminhos de retorno.

### Fase E — Backend

- Definir bytecode ou LLVM IR como backend escolhido;
- substituir o renderer textual por um emitter real;
- preservar debug info e spans;
- adicionar execução ou integração com o driver.

Atualização: o backend adotou bytecode estrutural como alvo inicial. A fachada
produz `BytecodeModule` a partir de `Instruction`, com operações próprias para
funções, valores, chamadas, blocos e controle de fluxo. O bytecode ainda não
tem serialização estável, verificador de pilha nem interpretador; ele é o
artefato de backend que substituirá gradualmente o renderer textual.

Atualização: `BytecodeModule` agora possui tabelas determinísticas de
constantes deduplicadas e funções, incluindo entrada opcional e quantidade de
instruções por função. Literais lowered preservam sua representação para que
instruções `const` apontem para a tabela em vez de dependerem de texto vazio.

Demanda nova: definir o formato de operandos, tabela de constantes, tabela de
funções e semântica de execução do bytecode antes de expor execução pelo CLI.
Até lá, `render_bytecode()` é exclusivamente uma visão de inspeção.

Atualização: o backend verifica o bytecode antes de devolver o módulo. A
verificação rejeita função ausente, referência inválida de constante,
instrução `const` sem constante, constante indevida em outra operação, uso de
valor antes da produção e entrada de função inválida. Os erros são convertidos
para `CodegenDiagnostic` e invalidam tanto o bytecode quanto o módulo.

Atualização: aridade e destinos de `BranchIf`, `Jump`, `Break`, `Continue`,
`BeginBlock` e `EndBlock` são verificados diretamente no bytecode.

Atualização: `Jump`, `Break` e `Continue` no bytecode agora carregam o índice
numérico da instrução-alvo, resolvido de `ControlTarget.target_id` para a
posição do label. O verificador rejeita alvo ausente, fora da tabela e alvo
anexado a uma operação que não realiza salto.

Atualização: `ElseBlockStart` é uma instrução estrutural própria, eliminando
a identificação do `else` pelo texto de debug. `BranchIf` passou a resolver o
caminho falso para o início do `else` ou para o fim do bloco quando não há
alternativa; o bytecode carrega e verifica esse offset numérico.

Demanda nova: representar também o caminho verdadeiro de `BranchIf` como
offset numérico. No modelo atual ele é queda para a instrução seguinte; isso
é válido, mas uma forma de bytecode serializável deve materializar ambos os
destinos sem depender dessa convenção implícita.

Atualização: `BranchIf.true_target` agora materializa a instrução seguinte
como offset numérico, enquanto `target` representa o caminho falso. O
verificador exige os dois destinos e rejeita `true_target` em operações que
não sejam branches.

Próximo marco do bytecode: definir valores de runtime e um frame de execução
mínimo para interpretar constantes, operações aritméticas e retorno.

Atualização: o backend agora possui `RuntimeValue`, `ExecutionFrame` e
`BytecodeExecution`. `execute_function` interpreta `enter_function`, `const`,
`return` e `leave_function`. Operações fora desse núcleo falham de forma
diagnosticável, sem execução parcial silenciosa.

Atualização: instruções de bytecode agora preservam `SemanticType` do valor
produzido. O runtime materializa constantes `i64`, `bool`, `String` e `unit`
como valores tipados; tipos ainda não decodificados mantêm a representação
literal. `bind` é aceito como operação sem efeito no frame enquanto `load` e
slots nomeados não forem implementados.

Demanda nova: completar a decodificação de `f64`, escapes de texto e demais
literais antes de expandir a VM. Depois, implementar `load`, `store`, `unary`,
`binary`, branches e chamadas por etapas.

Atualização: inteiros decimais são decodificados pelo runtime usando a API
segura de bytes de texto e constantes nomeadas da gramática decimal; o backend
não usa ABI privada.

Atualização: o frame mantém `RuntimeValue` tipado, mas a borda pública de
`BytecodeExecution` retorna texto próprio. Isso evita que um payload emprestado
de enum escape do frame enquanto o borrow checker selfhost ainda não oferece
cópia segura desse formato. A troca futura para um resultado tipado exige uma
operação de clone/move de enum comprovadamente segura na linguagem, não um
atalho de lifetime no backend.

Atualização: o lowering agora recebe a arena de expressões produzida pelo
parser e materializa dependências para `Unary`, `Binary`, acesso, casts,
receivers, índices, slices e controles com filhos. Isso preserva a ordem
pós-ordem dos valores e permite ao verificador garantir que todo operando foi
produzido antes de seu consumidor. `Unary` exige um operando e `Binary` dois;
essas aridades são verificadas no bytecode.

Atualização: o interpretador executa `neg`, `not`, aritmética inteira
(`add`, `sub`, `mul`, `div`, `rem`), comparações inteiras e `and`/`or`
booleanos. Divisão por zero, aridade inválida, operador desconhecido e tipo
incompatível encerram a execução com diagnóstico. Cada slot conserva também
seu `SemanticType`, evitando que texto com aparência numérica seja aceito como
inteiro durante a interpretação.

Atualização: `bitnot`, `bitand`, `bitor`, `bitxor`, `shl` e `shr` são
executáveis sobre inteiros. `load`/`store`, chamadas diretas com frames,
`BranchIf`, `Jump`, `Break`, `Continue` e delimitadores de bloco também usam o
executor compartilhado. Continuam pendentes `f64`, decodificação completa de
escapes, agregados, chamadas indiretas e a representação correta da
reavaliação de condições em loops.

Atualização: `while` e `loop` possuem região executável explícita. `LoopStart`
marca o destino de `continue`; as instruções da condição aparecem depois desse
marcador, `BranchIf` sai para `BlockEnd` quando falso e um `Continue` estrutural
fecha o back-edge. Como slots SSA são procurados do mais recente para o mais
antigo, cada iteração produz os novos valores da condição sem reutilizar o
resultado anterior. Iterações por range e Iterator continuam separadas porque
precisam materializar estado e binding do elemento.

Atualização: agregados nomeados carregam `member_names` paralelamente aos
operandos desde `LoweredExpression` até `BytecodeInstruction`. O verificador
exige a mesma aridade, e `FieldLoad` pesquisa o membro no próprio valor em vez
de assumir que a ordem do inicializador coincide com a declaração. Arrays usam
a mesma representação com a lista de nomes vazia e continuam indexáveis.

Atualização: referências de função são valores runtime nominais com
`FunctionId`. Um `load` não ligado pode resolver um símbolo de função, e
`CallIndirect` abre o mesmo `ExecutionFrame`, copia argumentos e preserva o
mesmo `ExecutionContext` usado por chamadas diretas.

Atualização: range e iteração por protocolo são kinds distintos na HIR.
Ranges carregam binding, início e fim; `ExecutionFrame` mantém `RangeState`
por instrução, publica o valor corrente como binding, incrementa o estado e
usa o mesmo back-edge numérico de loops. `for_each` permanece intencionalmente
sem fallback por índice: sua execução exige baixar chamadas ao Iterator
canônico, preservando a separação entre protocolo e estado interno da coleção.

Atualização: o CLI selfhost agora expõe `run-selfhost <arquivo>`. Ele executa
primeiro o pipeline completo, imprime os diagnósticos normais caso haja falha
e só então interpreta a função de entrada `FunctionId(0)`. A VM devolve o
valor renderizado ou erros de runtime com o prefixo `runtime:`. A fronteira
evita executar bytecode de programas semanticamente inválidos.

Atualização: o driver Rust reconhece `run-selfhost`, encaminha o subcomando e
o caminho canônico ao binário Nova e preserva `NOVA_SOURCE` durante a
transição. As fixtures `runtime/arithmetic.nova` e
`runtime/division_by_zero.nova` validaram a rota completa: `1 + 2 * 3` produz
`7` e divisão por zero encerra com diagnóstico de runtime. O pipeline passou
a carregar diagnóstico e backend em um único artefato interno, portanto a
execução não faz uma segunda passagem de lexer/parser nem duplica a impressão
dos tokens.

Atualização: as fixtures de comparação, booleano/unário e incompatibilidade
de tipos foram adicionadas. O teste de integração Rust
`nova_selfhost_runtime_vm_064` recompila o selfhost e valida aritmética,
comparação, booleano/unário, divisão por zero e rejeição de tipos pelo driver;
ele passou integralmente.

Demanda nova: permitir a seleção explícita da função de entrada e argumentos
antes de introduzir chamadas, parâmetros e recursão na VM. Depois, implementar
`load`/`store` e locais persistentes para que bindings sejam executáveis em vez
de meramente estruturais.

## Testes obrigatórios

### Estruturais

- função vazia;
- função com parâmetros;
- múltiplas funções;
- expressão aninhada;
- chamada com múltiplos argumentos;
- array e inicializador nomeado;
- IDs fora da arena;
- operandos em ordem incorreta.

### Operações

- constantes inteiras, floats, bool e texto;
- variável e atribuição;
- todas as operações binárias;
- operações unárias;
- cast;
- chamada direta e indireta;
- acesso e indexação.

### Controle

- `if`/`else`;
- `while`;
- `loop`;
- `for`;
- `for_each`;
- `break` e `continue` aninhados;
- retorno em todos os caminhos.

### Diagnósticos

- erro de tipo;
- erro de aridade;
- variável inexistente;
- leitura não inicializada;
- retorno incompatível;
- erro com `Span` correto;
- renderer determinístico.

## Critérios de aceite

A etapa estará concluída quando:

1. cada função tiver uma sequência independente e ordenada de instruções;
2. toda instrução possuir operandos e, quando aplicável, um valor produzido;
3. todos os valores tiverem tipo semântico conhecido ou erro estruturado;
4. branches, loops e retornos forem representados por blocos explícitos;
5. o renderer textual for apenas uma visão de debug;
6. os testes golden produzirem saída determinística;
7. nenhum código do compiler depender de nomes concretos de coleções,
   iteradores ou detalhes específicos da AST;
8. `nova check selfhost` e a suíte de codegen passarem sem warnings novos.

## Fora desta etapa

- otimização;
- register allocation;
- inlining;
- async lowering;
- geração nativa específica de plataforma;
- JIT;
- debug stepping completo.

## Arquitetura frontend/backend

O pipeline agora depende da fronteira `backend::codegen`, enquanto o frontend
fica responsável por lexer, parser, resolução, typecheck e lowering. O backend
recebe `LoweringResult` e expõe somente `emit`/`CodegenResult` pela fachada
`selfhost/src/backend/codegen.nova`.

Nova demanda registrada: a implementação histórica ainda está no arquivo
`frontend/codegen.nova` durante a migração. Ela deve ser movida para o backend
em uma etapa posterior, preservando a fachada e evitando dependências cíclicas.

### Locais e escopos — início

Foi adicionada a fronteira para uma futura tabela de locais, mas a coleta de
locais não foi ativada nesta rodada porque a ordem atual de emissão de
expressões antes de statements não permite provar inicialização definitiva.

Nova demanda registrada: reorganizar a emissão para preservar a ordem HIR
statement/expressão, ou introduzir uma análise de fluxo separada, antes de
rejeitar leituras antes da inicialização e validar mutabilidade.

Atualização: `backend::codegen` agora expõe `BackendModule`, `compile`,
`is_valid` e `render`. A fachada concentra o contrato do backend e mantém a
implementação legada isolada durante a migração.

Nova demanda registrada: migrar o corpo de emissão de
`frontend/codegen.nova` para `backend/codegen.nova` sem duplicar tipos nem
criar dependência cíclica; a fachada atual é uma etapa intermediária segura.

### Contrato operacional do backend — concluído nesta rodada

- `backend::codegen::compile` passou a ser o ponto de entrada usado pelo
  pipeline frontend;
- `BackendModule` expõe contagem de funções, contagem de erros, validade,
  renderização e labels sem vazar a sequência de migração para o pipeline;
- erros de codegen passaram a integrar `FrontendReport`, `total_errors`,
  `has_errors` e `exit_code`;
- o resumo do frontend agora informa também `codegen=<n>`.

Demanda nova: emitir diagnósticos de codegen com `Span` e incluí-los no
relatório, em vez de apenas contabilizar `CodegenResult.errors`. A migração
do corpo de emissão continua pendente e é o próximo marco estrutural.

Atualização: as mensagens de erro já atravessam `BackendModule` e são
impressas pelo pipeline como diagnósticos da fase `codegen`; o frontend não
acessa mais `CodegenResult.errors` diretamente. A localização ainda é
desconhecida nesta fase, portanto o formato não inventa linhas ou colunas.

Atualização: `LoweredFunction` agora preserva o `Span` do item de origem e
`CodegenResult.errors` contém `CodegenDiagnostic { message, span }`. Erros de
validação ligados a uma função passam a chegar ao CLI com sua localização; a
fachada do backend converte esses diagnósticos para o formato comum do
pipeline.

Demanda nova: promover as mensagens para `CodegenDiagnostic { message, span,
kind }` quando o lowering preservar spans para statements e valores. Erros de
controle ainda sem função associada usam `Span::unknown()` até essa propagação.

Constatação registrada: o parser atualmente preserva `item_spans`, porém não
exporta nem associa de forma completa os spans de statements e expressões
recursivas ao HIR. Antes de prometer diagnósticos por valor, criar handles de
origem estáveis no AST/lowering e exportar as respectivas arenas de span.

### Backend facade — progresso adicional

`BackendModule` agora também expõe contagens de locais e destinos de controle.
O pipeline continua consumindo somente a fachada, enquanto os detalhes do
formato estrutural permanecem internos ao backend.

Atualização: `FrontendReport` passou a registrar as métricas estruturais
`generated_locals` e `resolved_control_targets`, obtidas exclusivamente pela
API de `BackendModule`. O resumo do pipeline inclui ambas para inspeção do
bootstrap sem acessar `CodegenResult` diretamente.

Demanda nova: trocar a coleção linear atual de locais por uma tabela indexada
por `FunctionId` e `LocalId` quando a análise de escopo e inicialização for
introduzida. Isso permitirá validar shadowing, mutabilidade e leituras antes
da inicialização sem depender do renderer textual.

### VM: ordem de execução e locais — em andamento

Atualização: a emissão de expressões deixou de formar um prólogo global da
função. Cada árvore de expressão é emitida imediatamente antes do statement
que a consome, em pós-ordem e uma única vez. Isso preserva a semântica de
`let`/atribuição: um `load` posterior não pode mais ser colocado antes do
`bind` que inicializa o nome.

Atualização: a VM passou a manter bindings por frame e aliases de `ValueId`.
`bind`, `load` e `store` preservam o valor de origem sem extrair ou copiar
indevidamente o payload de `RuntimeValue`; reads, operações e `return` seguem
aliases até o slot materializado.

Demanda nova: substituir a lista linear temporária de bindings por uma tabela
de escopos quando blocos executáveis forem ativados. A estrutura atual mantém
shadowing e reassignment por ordem, mas ainda não descarta bindings ao sair de
um bloco.

Demanda nova: expor seleção nominal da função de entrada no CLI e no backend
antes de chamadas/argumentos/recursão. O `main` deve permanecer o padrão, e
uma entrada inexistente deve produzir diagnóstico de runtime determinístico.

Atualização: o backend passou a validar, após a emissão, a unicidade de IDs e
nomes de funções, a existência estrutural de cada `ControlTarget.target_id` e
a unicidade de `LocalId` dentro de cada função. Falhas tornam o módulo
inválido e entram no mesmo fluxo de diagnósticos do pipeline.

Demanda nova: substituir essas buscas lineares por tabelas indexadas quando
`FunctionId`, `LocalId` e `LabelId` se tornarem wrappers nominais; a versão
atual prioriza validação determinística sem introduzir uma coleção nova antes
de haver necessidade comprovada.

## Execução compartilhada: runtime e comptime

### Decisão arquitetural

O selfhost terá **um único formato de bytecode** e **um único executor**. O
bytecode produzido para código Nova normal será também o bytecode executado
durante a compilação por annotations e demais funcionalidades de comptime.
Não será criada uma segunda VM, um interpretador especial de annotations, nem
uma representação paralela de valores.

```text
AST -> resolver -> typecheck -> lowering -> bytecode
                                           |       |
                                   execução normal  comptime
                                           \       /
                                     executor compartilhado
```

Essa decisão preserva semântica única para chamadas, locais, agregados,
diagnósticos e depuração. Comptime apenas executa uma função marcada no mesmo
módulo, sob um contexto de capacidades diferente.

### Separação de responsabilidades

- O frontend reconhece annotations, valida seus argumentos e decide quando uma
  função deve executar durante a compilação.
- O lowering preserva a intenção de annotation e a identidade da função sem
  interpretar o seu corpo.
- O backend emite o mesmo `BytecodeModule` para código normal e comptime.
- O executor recebe um `ExecutionContext` explícito; ele determina quais
  intrínsecos/capacidades estão disponíveis, mas não altera instruções nem
  duplica a semântica do bytecode.
- O builder e a reflexão de tipos são serviços expostos ao contexto de
  comptime, não detalhes conhecidos pelo emitter.

### Contextos de execução

Introduzir uma enum nominal, inicialmente com:

```text
ExecutionMode::Runtime
ExecutionMode::Comptime
```

Cada execução deve possuir um contexto com:

- modo de execução;
- pilha de frames e orçamento de execução;
- coletor de diagnósticos com `Span` de chamada;
- saída de builder exclusiva de comptime;
- consulta de metadados de tipos exclusiva de comptime;
- política explícita para I/O, ambiente, filesystem e relógio.

`Runtime` não deve obter APIs de geração de código nem reflection de
compilador. `Comptime` não deve ganhar acesso implícito a estado mutável global
do compilador: qualquer capacidade nova precisa ser declarada no contexto.

### Intrínsecos de comptime

As funções especiais devem ser representadas como intrínsecos declarados e
resolvidos pelo símbolo, nunca por nomes de string procurados pelo executor.
O primeiro conjunto planejado é:

| Intrínseco | Contexto | Efeito |
| --- | --- | --- |
| `comptime.print` | Comptime | Acrescenta texto ao builder de saída/diagnóstico. |
| `comptime.emit` | Comptime | Acrescenta declaração ou fragmento estruturado ao builder. |
| `type_info` | Comptime | Converte um `TypeId` em metadados estruturados. |
| `type_by_name` | Comptime | Resolve um nome canônico explícito para `TypeInfo`. |
| `type_name` | Comptime | Produz o nome canônico de um tipo. |
| `type_fields` | Comptime | Consulta os campos e suas propriedades. |
| `type_methods` | Comptime | Consulta métodos e assinaturas. |

O comportamento é inspirado na ergonomia de reflexão de Jai, mas os dados
devem ser valores Nova tipados — por exemplo, `TypeInfo`, `FieldInfo` e
`MethodInfo` — e não texto ad-hoc. A apresentação textual pertence a `Impl
Display` ou a APIs de builder, nunca ao typechecker nem ao emitter.

Atualização: `SemanticType::canonical_name()` produz uma identidade owned e
recursiva para tipos aplicados, como `Result<Vec<i64>, Error>`. Comparação de
tipos, lowering de assinaturas e registro `BytecodeTypeInfo` não achatam mais
os argumentos genéricos. O `Impl Display` continua sendo a apresentação
borrowed simples; identidades que exigem construção usam explicitamente a API
canônica owned.

### Builder de compilação

O builder precisa receber operações estruturadas, não um buffer de Nova fonte
montado com concatenação de strings. A interface inicial deve permitir:

- registrar declaração, função, tipo, impl, campo ou atributo;
- preservar `Span` de origem e a pilha de expansão;
- gerar símbolos novos por uma API nominal;
- devolver uma lista ordenada de itens gerados;
- reportar colisões, ciclos e itens inválidos como diagnósticos normais.

Após a execução da annotation, o pipeline deve incorporar os itens gerados no
estágio definido para eles e reexecutar somente as fases necessárias. A ordem
exata de reanálise precisa ser especificada antes de habilitar geração de
itens; não é aceitável mutar AST ou tabelas de símbolos durante uma iteração
ativa do resolver.

### Fases de implementação

1. [x] Introduzir `ExecutionMode` e `ExecutionContext`, sem mudar o bytecode.
2. [x] Fazer `execute_function` receber o contexto e manter `Runtime` como padrão.
3. [ ] Adicionar registro nominal de intrínsecos e rejeitar um intrínseco fora do
   modo permitido com diagnóstico e `Span` da chamada. Registro e rejeição já
   estão concluídos; falta propagar o `Span` da expressão até a instrução.
4. [x] Implementar `comptime.print` ligado a um builder de saída estruturado.
   Mensagens e itens gerados ocupam coleções distintas no mesmo builder.
5. [x] Criar IDs nominais para tipos e os valores `TypeInfo`/`FieldInfo`/
   `MethodInfo` somente para leitura.
6. [x] Implementar um `CompilationBuilder` que registra itens estruturados e
   proveniência, inicialmente sem alterar o programa atual.
7. [x] Definir a rodada de expansão de annotations, detecção de ciclos, limites
   de recursos e reinjeção segura dos itens gerados no pipeline para o primeiro
   kind estrutural suportado.
8. [x] Permitir que annotations emitam funções `fn() -> unit` vazias através da
   API estrutural. Outros kinds permanecem fechados até possuírem payloads
   completos e validadores próprios.

Atualização: chamadas diretas agora carregam `FunctionId` resolvido no
bytecode. Cada instrução também pode carregar `IntrinsicId`; o texto de
`detail` ficou restrito a renderização e diagnóstico e não concede
capacidades. O módulo registra `comptime_print`, `comptime_emit`, `type_info`,
`type_name`, `type_fields` e `type_methods` a partir de declarações
`#[builtin(...)]`. Intrínsecos comptime são rejeitados no modo runtime.

Atualização: o executor possui pilha de `ExecutionFrame`, propaga o mesmo
`ExecutionContext` entre chamadas, transporta argumentos owned, liga nomes de
parâmetros e devolve o valor ao registrador de destino do chamador. O orçamento
de instruções e os diagnósticos pertencem à execução inteira. A fixture de
chamada `main -> add` retorna `42` no binário bootstrap.

Atualização: `comptime_print` consome um argumento pelo registro nominal e
escreve somente em `ExecutionContext::builder_output`; não escreve no stdout.
O pipeline já possui uma rodada inicial, posterior a parse/resolver/typecheck/
codegen válidos, que executa funções marcadas para comptime no mesmo módulo e
transporta saída e diagnósticos no `FrontendReport`.

Atualização: a seleção de entry points não usa mais o nome textual da
annotation. O resolver associa a annotation de usuário a um `FunctionId`
estável, que atravessa `ResolvedAnnotation`, `LoweredAttribute` e
`BytecodeAttribute`. A rodada comptime agenda exclusivamente atributos que
carregam essa identidade resolvida. O nome continua apenas como apresentação e
diagnóstico; uma ocorrência sintática não pode conceder execução por si só.
O verificador rejeita handler inexistente e handler sem `AnnotationId`.

Demanda nova: o buffer de strings de `comptime_print` é observabilidade
temporária. A fase 6 deve separar mensagens de diagnóstico de operações de
geração e introduzir `GeneratedItem`, proveniência e ordem determinística antes
de qualquer reinjeção no AST.

Atualização: a rodada não executa mais toda função que possua `#[comptime]`.
Uma função `fn handler() -> unit` marcada como comptime declara um handler; uma
ocorrência resolvida `#[handler]` em outra função é que agenda sua execução.
O resolver rejeita handler ausente, sem `#[comptime]`, com parâmetros ou com
retorno diferente de `unit`. A fixture `comptime_print.nova` cobre o fluxo
`#[generate] -> generate -> comptime_print`.

Atualização: `ResolvedAnnotation` possui estado explícito de validade.
Annotations de usuário que falham ao resolver o handler permanecem disponíveis
para diagnóstico, porém não recebem `AnnotationId` no lowering e não podem ser
agendadas pelo backend. A fixture `invalid_user_annotations.nova` cobre handler
ausente e assinatura incompatível.

Atualização: statements de expressão agora baixam para `BytecodeOp::Discard`,
com aridade verificada e exigência de valor previamente produzido. Eles não
usam mais `Other` como no-op implícito.

Atualização: `CompilationBuilder` separa mensagens de observabilidade de
`GeneratedItem`. Cada item possui ID, `GeneratedItemKind`, nome,
`AnnotationId` de origem e alvo da expansão. O contexto mantém a annotation e
o alvo ativos durante cada chamada. A reinjeção continua desabilitada enquanto
nenhum intrínseco estrutural registrar itens válidos.

Atualização: `#[builtin(comptime_emit)]` registra nominalmente o primeiro
intrínseco estrutural do builder. Ele recebe o nome de uma função, produz um
`GeneratedItemKind::Function` e preserva annotation, alvo, `Span` e profundidade
de expansão. Nomes vazios, colisões com o módulo, duplicatas no builder e o
limite nomeado de itens são rejeitados. `ComptimeExecution` transporta tanto a
contagem quanto a lista ordenada gerada. A fixture `comptime_emit.nova` cobre
essa fronteira sem habilitar reinjeção prematura.

Atualização: depois que toda a rodada de annotations termina, funções geradas
são convertidas em itens AST `fn() -> unit` com corpo vazio e `Span` de
proveniência. O pipeline executa novamente resolver, typecheck, lowering e
codegen sobre o programa expandido. Nenhuma tabela é mutada durante sua
iteração. Colisões com itens existentes e duplicatas na mesma rodada impedem
ciclos no conjunto de geração atualmente permitido; itens gerados não recebem
annotations implicitamente. O relatório expõe `expansion_rounds`.

Atualização: o contexto comptime usa um orçamento nomeado de instruções, ao
contrário do contexto runtime ilimitado. O limite pertence à execução inteira
e continua compartilhado por todos os frames de chamada.

Atualização: o bytecode possui uma tabela determinística `BytecodeTypeInfo`
para tipos encontrados nas assinaturas e instruções, com `TypeId`, nome e
categoria nominal. `RuntimeValue::TypeInfo`, `type_info(value)` e
`type_name(info)` usam IDs dessa tabela; `type_fields` e `type_methods`
retornam valores opacos e tipados `FieldInfoList` e `MethodInfoList`, ligados ao
`TypeId` consultado. Tipos aplicados possuem nomes canônicos recursivos e IDs
distintos para combinações diferentes de argumentos.

Atualização: o lowering transporta metadados nominais de structs, classes,
enums e traits. A tabela `BytecodeTypeInfo` preserva kind, campos tipados,
variantes e assinaturas de métodos de trait com IDs determinísticos. Métodos de
`impl` são anexados ao tipo-alvo em uma segunda passagem, independentemente da
ordem de declaração.

Atualização: as listas refletivas possuem leitura nominal indexada por
`field_count`, `field_name`, `field_type`, `method_count`, `method_name`,
`method_return_type`, `method_parameter_count` e `method_parameter_type`.
Índices negativos ou fora dos limites, listas do kind errado e tipos ausentes
produzem erros determinísticos. Resultados de tipo continuam sendo `TypeInfo`,
não nomes textuais; `type_name` permanece uma conversão explícita de
apresentação.

A fixture `comptime_reflection.nova` consulta `Person` por nome canônico,
obtém sua lista tipada de campos e imprime o primeiro nome através do builder.

Atualização: `ExecutionMode::{Runtime, Comptime}` e `ExecutionContext` foram
introduzidos no backend. `BackendModule::execute_function` continua criando
um contexto `Runtime` por padrão, enquanto `execute_function_with_context` e
`execute_comptime` entram no mesmo executor e no mesmo `BytecodeModule`.
O contexto já centraliza modo, contador/orçamento opcional de instruções,
diagnósticos e a saída reservada do builder; ainda não há intrínsecos que
possam escrever nessa saída.

Constatação registrada: `comptime` é palavra reservada em Nova, portanto a
fábrica do contexto usa o nome `ExecutionContext::for_comptime()`; o modo e o
conceito público continuam `Comptime`.

Demanda nova: propagar `ExecutionContext` pelos frames de chamadas quando
`Call` for executável. O contador de passos precisa continuar pertencendo à
execução inteira, e não reiniciar em cada frame.

Atualização: o lexer já expunha os delimitadores de attribute, e o parser agora
preserva `#[nome(args)]` no AST de funções, externs, traits, structs, classes e
enums. A sintaxe aceita, por exemplo, `#[builtin(iterator)]` e `#[comptime]`.
O parser não interpreta o nome da annotation: registro, capacidades e erros
semânticos continuam sendo responsabilidade das próximas fases.

Atualização: `Attribute` agora carrega seu próprio `Span`, abrangendo de `#`
até `]`. Isso permite que o futuro registro de annotations diagnostique a
annotation precisa, em vez de usar o item inteiro como fallback.

Atualização: attributes agora atravessam AST, `LoweredFunction`,
`FunctionSymbol` e `BytecodeFunction`, preservando nome, argumentos e `Span`.
O backend expõe consulta nominal por `FunctionId`, portanto o executor e a
futura rodada de annotations não precisam reler strings do código-fonte nem
consultar o lexer.

Atualização: o resolver agora atribui `AnnotationId` estável e classifica cada
registro como `Builtin`, `Comptime` ou `User`. Duplicatas são rejeitadas no
`Span` da segunda ocorrência; `#[comptime]` exige função com corpo e nenhum
argumento; `#[builtin(...)]` exige exatamente um nome de protocolo. A contagem
de annotations resolvidas também faz parte do relatório do pipeline.

Constatação registrada: `annotation` é palavra reservada em Nova e não pode ser
usada como identificador local; a implementação usa `registered` para o valor
consultado. Isso não altera o nome público do conceito nem sua sintaxe.

Atualização: `AnnotationId` agora atravessa resolver, lowering, símbolos de
função e `BytecodeAttribute`. O backend expõe consulta por ID; a consulta por
nome permanece somente para inspeção pública e não participa do agendamento.
Annotations inválidas não recebem ID, embora seus dados sintáticos continuem
disponíveis para diagnóstico.

Atualização: o executor não consulta mais `function_has_attribute` nem procura
o handler pelo nome. A validação textual existe apenas dentro do resolver,
onde nomes de fonte são transformados em identidades; capacidade e execução no
backend são decididas exclusivamente pelos IDs propagados.

Atualização: annotations `User` são resolvidas contra funções-annotation e têm
assinatura validada antes do lowering. A presença isolada de `#[comptime]` não
torna uma função executável durante a compilação; somente uma ocorrência de
annotation de usuário validada carrega o `FunctionId` do handler e agenda a
execução.

### Critérios de aceite

- Uma função sem annotation executa com o mesmo bytecode em `Runtime`.
- Uma annotation executa a mesma função/bytecode em `Comptime`, com contexto
  diferente e sem VM alternativa.
- Intrínsecos de comptime falham fora de `Comptime` de modo determinístico.
- `comptime.print` produz saída no builder sem misturar stdout do compilador.
- `type_info` expõe dados tipados e estáveis, não strings codificadas.

## Pendências para 100% do selfhost

Esta etapa de bytecode/comptime está funcionalmente próxima do fechamento,
mas o projeto de selfhosting inteiro só pode ser considerado completo quando:

- [ ] `IteratorIteration` baixar exclusivamente pelo Iterator builtin
  registrado, resolvendo `next` e `Item` sem conhecer coleções concretas;
- [ ] chamadas e diagnósticos carregarem o `Span` exato da expressão, não
  apenas o contexto confiável da função/annotation;
- [ ] `match`, `defer`, `unsafe`, agregados restantes e chamadas de método
  possuírem semântica executável completa no backend compartilhado;
- [ ] todos os kinds de `GeneratedItem` possuírem payload estrutural validado,
  reinjeção e detecção de ciclos entre múltiplas rodadas;
- [ ] reflexão incluir variantes de enum, associated types, traits implementados
  e modificadores de campos/métodos;
- [ ] seleção de entry point, argumentos do programa e ABI deixarem de assumir
  `FunctionId(0)`;
- [ ] o frontend selfhost compilar os próprios módulos e produzir o artefato de
  saída definido pelo driver sem depender de caminhos especiais do bootstrap;
- [ ] fixtures e integração completa forem validadas. A execução dessa
  validação está deliberadamente adiada por solicitação do usuário; nenhum
  `check` ou `bootstrap-selfhost` deve ser disparado automaticamente.
- Itens gerados carregam proveniência e participam de diagnósticos normais.
- Ciclos, excesso de passos e capacidades negadas são diagnósticos, nunca
  panic ou comportamento silencioso.

### Fora do escopo inicial

- execução de código nativo no comptime;
- I/O irrestrito, rede, relógio ou ambiente de processo;
- macros textuais que injetam fonte não parseada;
- serialização persistente de heap entre compilações;
- paralelismo de annotations antes de isolamento de contexto e builder.
