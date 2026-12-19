// SPDX-License-Identifier: GPL-3.0-or-later
//
// bsd_guest.s — teste de syscalls BSD escalares/fd + stack inicial (ABI Darwin arm64).
//
// Executa via `brk #0x80` com x16 = número da syscall (switch do runtime):
//   valida argc/argv/envp/auxv (AT_PAGESZ=16384, AT_ENTRY!=0, AT_RANDOM,
//   AT_EXECFN==argv[0], AT_UID==0, AT_NULL)
//   getuid/geteuid/getgid/getegid/getppid
//   gettimeofday (tp/tzp/mach_absolute_time)
//   open(O_CREAT|O_WRONLY|O_TRUNC, flags Darwin traduzidos) + write/close/access/unlink
//   symlink + readlink + unlink
//   mkdir (aceita EEXIST em reexecução) + access
//   pipe/dup/dup2 (alocando e substituindo)/fcntl(F_DUPFD,F_GETFD,F_SETFD)
//   ioctl(TIOCGWINSZ) em stdout (aceita 0 ou -ENOTTY)
//   imprime BSDOK e exit(0); em falha exit(<passo>) para diagnóstico.
//
// Códigos de saída: 90=stack/auxv, 91=identidade, 92=gettimeofday,
//   93=access/unlink/open, 94=symlink/readlink, 95=mkdir,
//   96=pipe/dup/dup2/fcntl, 97=ioctl.
//
// Números Darwin (XNU syscalls.master), NÃO Linux ARM64:
//   write=4 open=5 close=6 unlink=10 getuid=24 geteuid=25 access=33
//   getppid=39 dup=41 pipe=42 getgid=47 getegid=43 symlink=57 readlink=58
//   ioctl=54 dup2=90 fcntl=92 gettimeofday=116 mkdir=136
// Flags open Darwin: O_WRONLY=1 O_CREAT=0x200 O_TRUNC=0x400 O_EXCL=0x800.
// TIOCGWINSZ Darwin = 0x40087468 (o host usa 0x5413; o runtime traduz).

        .text
        .global _main
        .align 2

_main:
        mov     x19, sp                  // x19 = sp (argc/argv/envp/auxv)
        sub     x20, sp, #0x1000          // x20 = scratch (1KB abaixo de sp)

        // ---- stack inicial: argc/argv/envp/auxv ----
        ldr     x0, [x19]                 // argc
        cmp     x0, #1
        b.ne    fail90
        ldr     x1, [x19, #8]             // argv[0]
        cbz     x1, fail90
        ldr     x2, [x19, #24]            // envp[0] (ambiente vazio)
        cbnz    x2, fail90

        mov     x21, x19
        add     x21, x21, #32             // x21 = auxv
1:
        ldr     x22, [x21]                // tipo
        ldr     x23, [x21, #8]            // valor
        cbz     x22, auxv_done            // AT_NULL
        cmp     x22, #6                   // AT_PAGESZ
        b.ne    2f
        mov     x6, #16384
        cmp     x23, x6
        b.ne    fail90
2:      cmp     x22, #9                   // AT_ENTRY
        b.ne    3f
        cbz     x23, fail90
3:      cmp     x22, #25                  // AT_RANDOM
        b.ne    4f
        cbz     x23, fail90
4:      cmp     x22, #31                  // AT_EXECFN
        b.ne    5f
        ldr     x0, [x19, #8]             // argv[0]
        mov     x1, x23
        bl      strcmp
        cbnz    x0, fail90
5:      cmp     x22, #11                  // AT_UID
        b.ne    6f
        cbnz    x23, fail90
6:      add     x21, x21, #16
        b       1b
auxv_done:

        // argv[0] == "zold-arm-ikernel" (nome usado pelo runtime/JNI)
        adr     x0, expected_exe
        ldr     x1, [x19, #8]
        bl      strcmp
        cbnz    x0, fail90

        // ---- identidade ----
        mov     x0, #0
        mov     x16, #24                   // getuid
        brk     #0x80
        tbnz    x0, #63, fail91
        mov     x16, #25                   // geteuid
        brk     #0x80
        tbnz    x0, #63, fail91
        mov     x16, #47                   // getgid
        brk     #0x80
        tbnz    x0, #63, fail91
        mov     x16, #43                   // getegid
        brk     #0x80
        tbnz    x0, #63, fail91
        mov     x16, #39                   // getppid (runtime = init)
        brk     #0x80
        cmp     x0, #1
        b.ne    fail91

        // ---- gettimeofday ----
        add     x0, x20, #0x100            // tp
        add     x1, x20, #0x200            // tzp
        add     x2, x20, #0x300            // mach_absolute_time
        mov     x16, #116
        brk     #0x80
        cmp     x0, #0
        b.lt    fail92
        ldr     x4, [x20, #0x100]           // tv_sec (i64)
        ldr     x6, =1600000000
        cmp     x4, x6
        b.lt    fail92
        ldr     w5, [x20, #0x108]           // tv_usec (i32)
        ldr     w6, =1000000
        cmp     w5, w6
        b.hs    fail92
        ldr     x4, [x20, #0x200]            // tzp deve ser zero
        ldr     x5, [x20, #0x208]
        cbnz    x4, fail92
        cbnz    x5, fail92
        ldr     x4, [x20, #0x300]           // mach_absolute_time: 0 (não emulado)
        cbnz    x4, fail92

        // ---- open/write/close/access/unlink (flags Darwin) ----
        adr     x0, path_file
        mov     x1, #0x601                 // O_WRONLY|O_CREAT|O_TRUNC
        mov     x2, #0644
        mov     x16, #5                     // open
        brk     #0x80
        cmp     x0, #0
        b.lt    fail93o
        mov     x22, x0                    // fd
        mov     x0, x22
        adr     x1, msg_ok2
        mov     x2, #2
        mov     x16, #4                     // write
        brk     #0x80
        cmp     x0, #0
        b.lt    fail93w
        mov     x0, x22
        mov     x16, #6                     // close
        brk     #0x80
        cmp     x0, #0
        b.ne    fail93c
        adr     x0, path_file
        mov     x1, #0                     // F_OK
        mov     x16, #33                    // access
        brk     #0x80
        cmp     x0, #0
        b.ne    fail93a
        adr     x0, path_file
        mov     x1, #4                     // R_OK
        mov     x16, #33
        brk     #0x80
        cmp     x0, #0
        b.ne    fail93b
        adr     x0, path_file
        mov     x16, #10                    // unlink
        brk     #0x80
        cmp     x0, #0
        b.ne    fail93u
        mov     x16, #33                    // access -> deve falhar (ENOENT)
        brk     #0x80
        cmp     x0, #0
        b.ge    fail93x

        // ---- symlink/readlink/unlink ----
        // Criar o alvo como arquivo regular (o symlink aponta para ele).
        adr     x0, path_target
        mov     x1, #0x601                 // O_WRONLY|O_CREAT|O_TRUNC
        mov     x2, #0644
        mov     x16, #5                     // open
        brk     #0x80
        cmp     x0, #0
        b.lt    fail94
        mov     x22, x0                    // fd do alvo
        mov     x0, x22
        adr     x1, msg_ok2
        mov     x2, #2
        mov     x16, #4                     // write
        brk     #0x80
        cmp     x0, #0
        b.lt    fail94
        mov     x0, x22
        mov     x16, #6                     // close
        brk     #0x80
        cmp     x0, #0
        b.ne    fail94

        adr     x0, path_target
        adr     x1, path_link
        mov     x16, #57                    // symlink
        brk     #0x80
        cmp     x0, #0
        b.ne    fail94
        adr     x0, path_link
        add     x1, x20, #0x800            // buffer
        mov     x2, #256
        mov     x16, #58                    // readlink
        brk     #0x80
        cmp     x0, #0
        b.lt    fail94
        add     x1, x20, #0x800
        strb    wzr, [x1, x0]              // NUL-termina o buffer
        add     x0, x20, #0x800
        adr     x1, path_target
        bl      strcmp
        cbnz    x0, fail94
        adr     x0, path_link
        mov     x16, #10
        brk     #0x80
        cmp     x0, #0
        b.ne    fail94
        adr     x0, path_target
        mov     x16, #10
        brk     #0x80
        cmp     x0, #0
        b.ne    fail94

        // ---- mkdir (aceita EEXIST em reexecução) + access ----
        adr     x0, path_dir
        mov     x1, #0755
        mov     x16, #136                   // mkdir
        brk     #0x80
        cmp     x0, #0
        b.eq    mkdir_ok
        mov     x2, #-17                   // EEXIST
        cmp     x0, x2
        b.ne    fail95
mkdir_ok:
        adr     x0, path_dir
        mov     x1, #0
        mov     x16, #33
        brk     #0x80
        cmp     x0, #0
        b.ne    fail95

        // ---- pipe/dup/dup2/fcntl ----
        add     x0, x20, #0x400            // int fds[2]
        mov     x16, #42                    // pipe
        brk     #0x80
        cmp     x0, #0
        b.ne    fail96
        ldr     w21, [x20, #0x400]          // r
        ldr     w22, [x20, #0x404]          // w

        mov     x0, x22
        adr     x1, msg_hi
        mov     x2, #3                     // "hi\0"
        mov     x16, #4
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x0, x21
        add     x1, x20, #0x800
        mov     x2, #3
        mov     x16, #3                     // read
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        add     x0, x20, #0x800
        adr     x1, msg_hi
        bl      strcmp
        cbnz    x0, fail96

        mov     x0, x21
        mov     x16, #41                    // dup
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x23, x0                    // r2
        cmp     x23, x21
        b.eq    fail96
        mov     x0, x22
        adr     x1, msg_dup
        mov     x2, #4                     // "dup\0"
        mov     x16, #4
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x0, x23
        add     x1, x20, #0x800
        mov     x2, #4
        mov     x16, #3
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        add     x0, x20, #0x800
        adr     x1, msg_dup
        bl      strcmp
        cbnz    x0, fail96

        mov     x0, x21
        mov     x1, #20                    // fd alvo inexistente
        mov     x16, #90                    // dup2 (aloca)
        brk     #0x80
        cmp     x0, #0
        b.ne    fail96
        mov     x0, x22
        adr     x1, msg_dup2
        mov     x2, #5                     // "dup2\0"
        mov     x16, #4
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x0, #20
        add     x1, x20, #0x800
        mov     x2, #5
        mov     x16, #3
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        add     x0, x20, #0x800
        adr     x1, msg_dup2
        bl      strcmp
        cbnz    x0, fail96

        mov     x0, x22
        mov     x16, #41                    // dup(w) -> w2
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x23, x0
        mov     x0, x21
        mov     x1, x23
        mov     x16, #90                    // dup2(r, w2) substitui w2
        brk     #0x80
        cmp     x0, #0
        b.ne    fail96
        mov     x0, x22
        adr     x1, msg_dup2
        mov     x2, #5
        mov     x16, #4
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x0, x23
        add     x1, x20, #0x800
        mov     x2, #5
        mov     x16, #3
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        add     x0, x20, #0x800
        adr     x1, msg_dup2
        bl      strcmp
        cbnz    x0, fail96

        mov     x0, x22
        mov     x16, #41
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x23, x0                    // dup_fd via fcntl abaixo? não: este é outro dup
        // fcntl F_DUPFD (0) em w
        mov     x0, x22
        mov     x1, #0
        mov     x2, #0
        mov     x16, #92                    // fcntl
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x23, x0                    // fd duplicado
        mov     x0, x23
        adr     x1, msg_fcntl
        mov     x2, #6                     // "fcntl\0"
        mov     x16, #4
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        mov     x0, x21
        add     x1, x20, #0x800
        mov     x2, #6
        mov     x16, #3
        brk     #0x80
        cmp     x0, #0
        b.lt    fail96
        add     x0, x20, #0x800
        adr     x1, msg_fcntl
        bl      strcmp
        cbnz    x0, fail96

        // fcntl F_GETFD(1)/F_SETFD(2, FD_CLOEXEC=1)/F_GETFD
        mov     x0, x22
        mov     x1, #1
        mov     x2, #0
        mov     x16, #92
        brk     #0x80
        cmp     x0, #0
        b.ne    fail96
        mov     x0, x22
        mov     x1, #2
        mov     x2, #1
        mov     x16, #92
        brk     #0x80
        cmp     x0, #0
        b.ne    fail96
        mov     x0, x22
        mov     x1, #1
        mov     x2, #0
        mov     x16, #92
        brk     #0x80
        cmp     x0, #1
        b.ne    fail96

        // ---- ioctl(TIOCGWINSZ) em stdout: 0 ou -ENOTTY ----
        mov     x0, #1
        ldr     x1, =0x40087468
        add     x2, x20, #0x900
        mov     x16, #54                    // ioctl
        brk     #0x80
        cmp     x0, #0
        b.eq    ioctl_ok
        mov     x2, #-25                   // ENOTTY
        cmp     x0, x2
        b.eq    ioctl_ok
        b       fail97
ioctl_ok:

        // ---- sucesso ----
        mov     x0, #1
        adr     x1, msg_ok
        mov     x2, #6
        mov     x16, #4
        brk     #0x80
        mov     x0, #0
        mov     x16, #1                     // exit
        brk     #0x80

fail90:  mov     x0, #90
        b       exit
fail91:  mov     x0, #91
        b       exit
fail92:  mov     x0, #92
        b       exit
fail93:  mov     x0, #93
        b       exit
fail93o: mov     x0, #100
        b       exit
fail93w: mov     x0, #101
        b       exit
fail93c: mov     x0, #102
        b       exit
fail93a: mov     x0, #103
        b       exit
fail93b: mov     x0, #104
        b       exit
fail93u: mov     x0, #104
        b       exit
fail93x: mov     x0, #105
        b       exit
fail94:  mov     x0, #94
        b       exit
fail95:  mov     x0, #95
        b       exit
fail96:  mov     x0, #96
        b       exit
fail97:  mov     x0, #97
        b       exit

exit:
        mov     x16, #1
        brk     #0x80

// strcmp(x0 = s1, x1 = s2) -> x0 = 0 se iguais, 1 se diferentes
strcmp:
        mov     x2, x0
1:      ldrb    w3, [x2], #1
        ldrb    w4, [x1], #1
        cmp     w3, w4
        b.ne    2f
        cbz     w3, 3f
        b       1b
2:      mov     x0, #1
        ret
3:      mov     x0, #0
        ret

// Dados (todos em .text, já que o gerador extrai apenas .text).
expected_exe: .asciz "zold-arm-ikernel"
path_file:    .asciz "/tmp/zold_bsd_guest_file"
path_target:  .asciz "/tmp/zold_bsd_guest_target"
path_link:    .asciz "/tmp/zold_bsd_guest_link"
path_dir:     .asciz "/tmp/zold_bsd_guest_dir"
msg_ok:       .ascii "BSDOK\n"
msg_ok2:      .ascii "ok"
msg_hi:       .asciz "hi"
msg_dup:      .asciz "dup"
msg_dup2:     .asciz "dup2"
msg_fcntl:    .asciz "fcntl"
