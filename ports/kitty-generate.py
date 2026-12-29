# Run by ports/kitty.sh, in kitty's source tree, with the kitty of the same
# version's official Linux build: kitty +launch kitty-generate.py <that kitty>
#
# kitty generates its shaders (Slang -> GLSL, with the slangc of that build)
# and part of the kitten's Go code by running kitty itself, which a cross
# build cannot do with the kitty it has just built.  The results depend only
# on kitty's source: the Go files are the same as those made in MINIX.
# Without the SIMD assembly generator (pure Go: "go run", kitty.sh).

import mimetypes
import os
import subprocess
import sys

# Only Python's own table of MIME types, not the build host's.
mimetypes.init([])

sys.path.insert(0, os.getcwd())  # the gen package (kitty's modules are loaded already)
kitty = sys.argv[1]  # sys.executable is empty in some containers
import gen.go_code as go_code  # noqa: E402

go_code.start_simdgen = lambda: subprocess.Popen(['true'])
go_code.main([kitty, 'go-code'])
subprocess.run([kitty, '+launch', 'kitty/shaders/slang.py', '',
                'build/shaders', 'shaders'], check=True)
