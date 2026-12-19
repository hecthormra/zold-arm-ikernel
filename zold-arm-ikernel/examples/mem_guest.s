// SPDX-License-Identifier: GPL-3.0-or-later
//
// mem_guest.s — teste de syscalls de memória para o runtime ARM64 (ABI Darwin/XNU).
//
// Executa, via `brk #0x80` (o switch do runtime) com x16 = número da syscall:
//   mmap(197) anônimo 0x1000 RW
//   store 'A' no mapping (testa escrita)
//   mprotect(74) PROT_READ
//   load 'A' de volta (testa leitura sob PROT_READ)
//   munmap(73)
//   brk(214): cresce 0x2000, escreve/lê 'H' na área expandida, shrink
//   exit(0) se tudo OK; caso contrário exit(<passo>) para diagnóstico.
//
// Códigos de saída: 10=mmap, 20=mprotect, 30=leitura, 40=munmap,
//   50=brk0, 60=brk+grow, 70=brk escreve/lee, 80=brk shrink.
//
// Números Darwin (XNU syscalls.master), NÃO Linux ARM64:
//   read=3 write=4 exit=1 mmap=197 munmap=73 mprotect=74 brk=214 (extensão do runtime)

        .text
        .global _main
        .align 2

_main:
        // write(1, "MEMOK\n", 6) no início: confirma que write para stdout funciona
        mov     x0, #1
        adr     x1, msg_ok
        mov     x2, #6
        mov     x16, #4                  // write
        brk     #0x80

        // mmap(NULL, 0x1000, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANON, -1, 0)
        mov     x0, #0
        mov     x1, #0x1000
        mov     x2, #3                  // PROT_READ | PROT_WRITE
        mov     x3, #0x1002             // MAP_PRIVATE(0x2) | MAP_ANON(0x1000)
        mov     x4, #-1                 // fd = -1 (anônimo)
        mov     x5, #0                  // offset
        mov     x16, #197                // mmap
        brk     #0x80
        cmp     x0, #0
        b.lt    fail10
        mov     x6, x0                  // salva o ponteiro do mapping

        // store 'A' no mapping (testa escrita)
        mov     w1, #0x41
        strb    w1, [x6]

        // mprotect(mapping, 0x1000, PROT_READ)
        mov     x0, x6
        mov     x1, #0x1000
        mov     x2, #1                  // PROT_READ
        mov     x3, #0
        mov     x4, #0
        mov     x5, #0
        mov     x16, #74                 // mprotect
        brk     #0x80
        cmp     x0, #0
        b.ne    fail20

        // load 'A' de volta (testa leitura sob PROT_READ)
        ldrb    w2, [x6]
        cmp     w2, #0x41
        b.ne    fail30

        // munmap(mapping, 0x1000)
        mov     x0, x6
        mov     x1, #0x1000
        mov     x16, #73                 // munmap
        brk     #0x80
        cmp     x0, #0
        b.ne    fail40

        // brk(0) -> break inicial (deve ser > 0 após init_brk no load)
        mov     x0, #0
        mov     x16, #214                // brk (extensão do runtime)
        brk     #0x80
        cmp     x0, #0
        b.le    fail50
        mov     x6, x0                  // salva o break atual

        // brk(current + 0x2000) -> deve retornar current + 0x2000
        mov     x9, x6
        add     x9, x9, #0x2000
        mov     x0, x6
        add     x0, x0, #0x2000
        mov     x16, #214
        brk     #0x80
        cmp     x0, x9
        b.ne    fail60

        // escreve 'H' em current+0x1000 (área recém-expandida) e lê de volta
        mov     x0, x6
        add     x0, x0, #0x1000
        mov     w1, #0x48
        strb    w1, [x0]
        ldrb    w2, [x0]
        cmp     w2, #0x48
        b.ne    fail70

        // shrink brk de volta para current
        mov     x0, x6
        mov     x16, #214
        brk     #0x80
        cmp     x0, x6
        b.ne    fail80

        // sucesso: write(1, "MEMOK\n", 6); exit(0)
        mov     x0, #1
        adr     x1, msg_ok
        mov     x2, #6
        mov     x16, #4                  // write
        brk     #0x80
        mov     x0, #0
        mov     x16, #1                  // exit
        brk     #0x80

fail10:  mov     x0, #10
        b       exit
fail20:  mov     x0, #20
        b       exit
fail30:  mov     x0, #30
        b       exit
fail40:  mov     x0, #40
        b       exit
fail50:  mov     x0, #50
        b       exit
fail60:  mov     x0, #60
        b       exit
fail70:  mov     x0, #70
        b       exit
fail80:  mov     x0, #80
        b       exit

exit:
        mov     x16, #1                  // exit
        brk     #0x80

// Dados na mesma seção .text para o blob flat ficar contínuo.
msg_a:    .ascii "A"
        .align 4
buf:     .skip 16
msg_ok:   .ascii "MEMOK\n"
msg_fail: .ascii "MEMFAIL\n"