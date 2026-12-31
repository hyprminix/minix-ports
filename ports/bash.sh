# bash 5.3 with the official fixes up to number 20 (they are in the patch):
# the interactive shell of the desktop.  Terminal library: the base
# system's libterminfo.  No NLS (no gettext in base).  bash's configure
# runs test programs; the bash_cv_* answers are those of NetBSD.
# The patch also leaves out job control (Ctrl+Z, fg, bg), which MINIX does
# not have, and takes ^R and ^T from the terminal driver while it reads a line.
COMMENT="The GNU Bourne Again Shell"
HOMEPAGE=https://www.gnu.org/software/bash/
LICENSE=gnu-gpl-v3
CATEGORIES=shells
VERSION=5.3.20
URL=https://ftp.gnu.org/gnu/bash/bash-5.3.tar.gz
SRCNAME=bash-5.3
TARBALL=bash-5.3.tar.gz

port_configure() {
	bash_cv_termcap_lib=libterminfo \
	bash_cv_getcwd_malloc=yes bash_cv_job_control_missing=present \
	bash_cv_sys_named_pipes=present bash_cv_func_sigsetjmp=present \
	bash_cv_func_strcoll_broken=no bash_cv_must_reinstall_sighandlers=no \
	bash_cv_dup2_broken=no bash_cv_pgrp_pipe=no \
	bash_cv_unusable_rtsigs=yes bash_cv_dev_fd=absent \
	bash_cv_dev_stdin=absent bash_cv_wexitstatus_offset=8 \
	autotools_configure --disable-nls --without-bash-malloc \
		--docdir="$PREFIX/share/doc/bash"
}
port_build() { autotools_build; }
port_install() {
	autotools_install
	rm -f "$DESTDIR$PREFIX/bin/bashbug" "$DESTDIR$PREFIX/share/man/man1/bashbug.1"
	rm -rf "$DESTDIR$PREFIX/lib/bash" "$DESTDIR$PREFIX/include/bash" \
	    "$DESTDIR$PREFIX/lib/pkgconfig/bash.pc"
}
