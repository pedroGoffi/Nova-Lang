# Spec: reflexão de tipos em comptime

Status: bloqueado na implementação, prioridade alta.

Este spec descreve o próximo incremento obrigatório do selfhosting. O caso de
aceitação é [`comptime_reflection.nova`](./comptime_reflection.nova).

## Objetivo

Fazer o pipeline selfhost resolver metadados nominais durante a execução de
funções `#[comptime]`, sem lógica especial para `Person` ou para qualquer
outro nome concreto.

O fluxo esperado é:

```text
AST → resolver → typecheck → lowering → bytecode → execução comptime
                                                     ↓
                                      type_by_name → type_fields → field_name
```

## Bloqueio atual

O bootstrap falha ao compilar [`register_nominal_type`](../../src/backend/codegen.nova)
com:

```text
NOVA-T001: cannot establish lifetime for borrowed return: no borrowed input parameter
ownership: in function 'backend__codegen__register_nominal_type'
```

Não contornar o erro desativando o typechecker, alterando o ownership global ou
adicionando conhecimento de `Person` ao compilador.

## Requisitos de implementação

### 1. Registro nominal

Implementar `register_nominal_type` em
[`codegen.nova`](../../src/backend/codegen.nova) respeitando o ownership da
linguagem:

- localizar o tipo pelo nome sem manter uma referência mutável de `Vec` durante
  a construção do novo registro;
- construir um `BytecodeTypeInfo` local e substituir/adicionar o elemento com
  uma operação de valor (`set`/`push`);
- preservar o `id` estável do tipo;
- registrar `Struct`, `Class`, `Enum` e `Trait`;
- copiar os nomes e tipos dos campos para `BytecodeFieldInfo`;
- copiar os nomes das variantes;
- não retornar referências derivadas de variáveis locais;
- não duplicar entradas já criadas pelo registro semântico.

Se uma API da `Vec` impedir a implementação segura, criar uma pequena função
auxiliar que retorne um valor owning. Não usar ponteiros crus para contornar o
verificador.

### 2. Coleta de metadados

Em `collect_type_metadata`:

- coletar tipos usados por parâmetros, retornos e instruções;
- enriquecer esses registros com os tipos nominais produzidos pelo lowering;
- manter a tabela disponível no `BackendModule` antes da execução comptime;
- garantir que o nome fonte `Person` esteja presente sem hardcode.

### 3. Intrínsecos de reflexão

Validar as implementações de `type_by_name`, `type_fields` e `field_name`:

- `type_by_name(String)` deve procurar na tabela de tipos do módulo;
- nome inexistente deve produzir erro comptime explícito;
- `type_fields(TypeInfo)` deve devolver os campos na ordem declarada;
- índice negativo ou fora dos limites deve produzir erro comptime;
- `field_name(FieldInfoList, index)` deve devolver uma `String` owning;
- as funções builtin declaradas no fixture continuam sendo declarações Nova;
  o backend apenas conecta os intrínsecos registrados.

### 4. Execução e isolamento

- o mesmo bytecode usado pelo pipeline normal deve ser usado no comptime;
- não criar um segundo modelo de AST ou de tipos somente para reflexão;
- não adicionar tratamento especial para `Person`, `name` ou `age`;
- preservar o relatório de erros com fase `comptime` e span quando disponível;
- manter a expansão de itens separada da tabela de metadados.

## Critérios de aceitação

O trabalho desta etapa só está concluído quando todos os comandos abaixo
passarem:

```sh
target/debug/nova bootstrap-selfhost --all-errors

selfhost/target/nova-selfhost parse-selfhost \
  "$PWD/selfhost/tests/runtime/comptime_reflection.nova"

target/debug/nova run-selfhost \
  "$PWD/selfhost/tests/runtime/float_arithmetic.nova"

target/debug/nova run-selfhost \
  "$PWD/selfhost/tests/runtime/while_loop.nova"

target/debug/nova run-selfhost \
  "$PWD/selfhost/tests/runtime/range_loop.nova"
```

Para o fixture de reflexão, o resultado esperado é:

```text
frontend errors: parse=0, resolver=0, typecheck=0, codegen=0, comptime=0
comptime-output: "name"
```

Os contadores adicionais podem variar, mas nenhum erro de frontend pode ser
reportado.

## Testes negativos obrigatórios

Adicionar fixtures para verificar:

1. `type_by_name("Missing")` falha em comptime;
2. `field_name(fields, -1)` falha em comptime;
3. `field_name(fields, 99)` falha em comptime;
4. um `Enum` expõe variantes sem campos espúrios;
5. dois tipos com nomes distintos não compartilham metadados.

## Ordem de execução para o Codex

1. Corrigir o lifetime de `register_nominal_type` sem desabilitar análises.
2. Rodar `bootstrap-selfhost --all-errors`.
3. Se surgir novo erro, registrar neste arquivo em “Bloqueio atual” e corrigir
   o próximo erro antes de avançar.
4. Rodar o fixture de reflexão e corrigir a tabela/intrínsecos.
5. Adicionar os testes negativos.
6. Atualizar este arquivo para `Status: concluído` somente após todos os
   critérios de aceitação passarem.

## Fora de escopo

- async comptime;
- geração de código específica para reflexão;
- otimização de lookup;
- mudanças no protocolo geral de `Iterator`;
- hardcode de tipos, campos ou nomes do fixture.

