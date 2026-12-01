# kbview

Overlay de teclado e mouse para streams e gravações no Windows. Mostra o que você aperta em tempo real e funciona no OBS com Chroma Key.

<!-- ![kbview](assets/screenshot.png) placeholder -->

## Como usar

1. Baixe o `.zip` em [**Releases**](../../releases) e extraia em uma pasta onde você possa gravar (Documentos, Downloads...). **Não use "Arquivos de Programas".**
2. Abra o `kbview.exe`. O ícone aparece na bandeja, perto do relógio.
3. Clique com o botão direito no ícone ou na janela do app para abrir as **Propriedades**, **editar o layout**, **travar a posição** ou **sair**.
4. Arraste a janela com o botão esquerdo para posicioná-la (com a posição destravada).

Requisitos: Windows 10 ou 11 (64 bits).

## No OBS

1. Adicione uma fonte **Captura de Janela** e escolha o `kbview.exe`. Se não aparecer ou bugar, selecione o método **BitBlt**.
2. Adicione o filtro **Chroma Key** com a cor definida em *Propriedades → Cores → Fundo do overlay* (verde por padrão).

## Dicas

- Personalize fonte, cores, bordas e layout nas **Propriedades**. As mudanças aparecem na hora.
- Os layouts ficam na pasta `layouts\`. Crie uma cópia na aba **Layout** para editar sem mexer nos originais.
- Para fechar o programa: `LCtrl + LShift + F12` ou só fechar a janela.

## Aviso sobre antivírus

O kbview lê o teclado e o mouse globalmente para mostrar o que você aperta, e por isso alguns antivírus podem marcá-lo como suspeito (falso positivo). Ele não grava nem envia dados e não usa internet. O código é aberto aqui, e você pode compilar sozinho.

Se o Windows mostrar "O Windows protegeu o computador", clique em **Mais informações → Executar assim mesmo**.

## Compilar

Precisa do [Rust](https://rustup.rs).

```
cargo build --release
```

O executável sai em `target\release\kbview.exe`. O `build.bat` gera o `.zip` de distribuição.
