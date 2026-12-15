# Autoupdate

A IDE se atualiza pelo [plugin oficial do Tauri](https://v2.tauri.app/plugin/updater/). O fluxo é este:

1. Ao abrir, depois de alguns segundos, e a cada 6 horas, a IDE lê o `latest.json` da **última release publicada**:
   `https://github.com/Braian-de-Liz/Graph-Visuals/releases/latest/download/latest.json`.
2. Se houver uma versão maior que a instalada, aparece um botão `↓ vX.Y.Z` na barra superior. Nada é baixado sozinho.
3. O botão abre as notas da versão. Em **Atualizar e reiniciar**, a IDE confere primeiro arquivos não salvos e sessões de agente em execução, que são encerradas, igual a fechar a janela. Depois baixa o instalador e confere a assinatura com a chave pública embutida no app. No Windows o instalador roda em modo `passive` (só a barra de progresso) e a IDE reabre.

Em **Configurações → Atualizações** dá para desligar a verificação automática e procurar a qualquer momento com **Verificar agora**.

A verificação só lê o `latest.json` público. Nenhum dado do projeto, dos agentes ou do usuário é enviado.

## Configuração única (mantenedor)

O instalador da atualização precisa ser assinado. A chave privada fica só com você e nos secrets do GitHub; a pública vai no código.

1. Gere o par de chaves **na sua máquina**, nunca dentro do repositório:

   ```bash
   npm run tauri signer generate -- -w ~/.tauri/graph-visuals.key
   ```

   No Windows (PowerShell), use `-w $env:USERPROFILE\.tauri\graph-visuals.key`. Escolha uma senha e guarde a senha e o arquivo `.key` num lugar seguro. **Se a chave privada for perdida, quem já instalou não recebe mais atualizações** e terá que baixar o instalador de novo à mão.

2. Copie o conteúdo de `graph-visuals.key.pub` para `plugins.updater.pubkey` em `src-tauri/tauri.conf.json`. **Já feito:** a chave pública atual (id `C7CC48C3E690CE6A`) está no arquivo. Trocar essa chave faz as versões já instaladas recusarem as atualizações novas.

3. No GitHub, em **Settings → Secrets and variables → Actions**, crie:

   | Secret | Valor |
   |---|---|
   | `TAURI_SIGNING_PRIVATE_KEY` | o conteúdo do arquivo `graph-visuals.key` |
   | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | a senha escolhida no passo 1 |

Sem o secret ou com a chave pública ainda no placeholder, o workflow **Release** para logo no início, com a explicação no log.

## Publicando uma atualização

O processo de release é o mesmo do README: subir a versão nos três arquivos, rodar **Actions → Release** e publicar o rascunho. O workflow:

- liga `bundle.createUpdaterArtifacts` só no build da release, para que `npm run tauri build` local continue funcionando sem a chave;
- assina o instalador e anexa `latest.json` e o `.sig` à release.

As IDEs instaladas só enxergam a versão nova **depois que o rascunho é publicado**, porque rascunhos não contam como "latest". O texto da release, vindo de `.github/release-notes.md`, aparece como notas no aviso de atualização.

## Observações

- A versão 0.1.0 foi lançada sem o updater. Quem estiver nela precisa instalar a próxima versão à mão uma vez; dali em diante as atualizações chegam pela IDE.
- O `latest.json` aponta para o instalador `-setup.exe` (NSIS). Quem instalou pelo `.msi` também recebe a atualização pelo `-setup.exe`.
- Fora do app instalado (`npm run dev` no navegador), a verificação é desligada.
