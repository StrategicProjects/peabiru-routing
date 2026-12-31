// We need to forward routine registration from C to Rust
// to avoid the linker removing the static library.

#include <R_ext/Rdynload.h>

void R_init_peabiru_extendr(void *dll);
void register_extendr_panic_hook(void);

void R_init_peabiru(void *dll) {
    register_extendr_panic_hook();
    R_init_peabiru_extendr(dll);
    // Native routines are only reachable through their registered symbols.
    R_forceSymbols((DllInfo *) dll, TRUE);
}
