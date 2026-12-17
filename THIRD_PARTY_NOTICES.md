# Third-party notices

Retrofit itself is free software under the GNU General Public License, version 3 or later. Its source is at
https://github.com/Ribbonfire/Retrofit. The copies of this file that ship with Retrofit end with the licence's full
text.

`retrofit.dll`, `retrofit_core.dll` and the setup, `Retrofit-<version>-setup.exe`, contain code from these components,
each used under the MIT licence where it offers a choice:

| Component | Licence | Copyright |
| --- | --- | --- |
| The Rust Standard Library and the crates it bundles | MIT OR Apache-2.0 | The Rust Project Developers (https://thanks.rust-lang.org) and the authors its COPYRIGHT-library file names |
| Unicode data tables in the Rust core library | Unicode-3.0 | Unicode, Inc. |
| windows-sys 0.61.2, windows-link 0.2.1 | MIT OR Apache-2.0 | Microsoft Corporation |
| ed25519-dalek 3.0.0 | BSD-3-Clause | isis agora lovecruft |
| curve25519-dalek 5.1.0 | BSD-3-Clause | isis agora lovecruft, Henry de Valence, The Beneficial AI Foundation |
| subtle 2.6.1 | BSD-3-Clause | Isis Agora Lovecruft, Henry de Valence |
| ed25519 3.0.0, signature 3.0.0 | MIT OR Apache-2.0 | RustCrypto Developers |
| sha2 0.11.3, digest 0.11.3, block-buffer 0.12.1, crypto-common 0.2.2, hybrid-array 0.4.15, cpufeatures 0.3.1 | MIT OR Apache-2.0 | The RustCrypto Project Developers and the authors named below |
| typenum 1.20.1 | MIT OR Apache-2.0 | Paho Lurie-Gregg |
| cfg-if 1.0.5 | MIT OR Apache-2.0 | Alex Crichton |

The setup contains one more and carries SM-DLL-Injector:

| Component | Licence | Copyright |
| --- | --- | --- |
| anyhow 1.0.104 | MIT OR Apache-2.0 | David Tolnay |
| SM-DLL-Injector v1.8 (`vcruntime140_1.dll`) | GPL-3.0 | QuestionableM |

## SM-DLL-Injector

The setup carries SM-DLL-Injector's v1.8 release file unchanged and installs it into the game folder as
`vcruntime140_1.dll`. It is free software under the GNU General Public License, version 3. Its source code, tag
v1.8 (commit 260b377), is at <https://github.com/QuestionableM/SM-DLL-Injector>, and the licence's text at
<https://www.gnu.org/licenses/gpl-3.0.txt>.

## MIT License

Copyright (c) The Rust Project Developers
Copyright (c) Microsoft Corporation.
Copyright (c) David Tolnay
Copyright (c) 2018-2026 RustCrypto Developers
Copyright (c) 2016-2026 The RustCrypto Project Developers
Copyright (c) 2016-2017 Artyom Pavlov
Copyright (c) 2009-2013 Mozilla Foundation
Copyright (c) 2006-2009 Graydon Hoare
Copyright (c) 2014 Paho Lurie-Gregg
Copyright (c) 2014 Alex Crichton

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## BSD 3-Clause License

ed25519-dalek: Copyright (c) 2017-2019 isis agora lovecruft. All rights reserved.
curve25519-dalek: Copyright (c) 2016-2021 isis agora lovecruft. All rights reserved.
curve25519-dalek: Copyright (c) 2016-2021 Henry de Valence. All rights reserved.
curve25519-dalek: Copyright (c) 2025-2026 The Beneficial AI Foundation. All rights reserved.
subtle: Copyright (c) 2016-2017 Isis Agora Lovecruft, Henry de Valence. All rights reserved.
subtle: Copyright (c) 2016-2024 Isis Agora Lovecruft. All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following
disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products
derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF
THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

## Unicode License v3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2024 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING
DATA FILES, AND/OR SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE TERMS AND CONDITIONS OF THIS
AGREEMENT. IF YOU DO NOT AGREE, DO NOT DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a copy of data files and any associated
documentation (the "Data Files") or software and any associated documentation (the "Software") to deal in the Data
Files or Software without restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, and/or sell copies of the Data Files or Software, and to permit persons to whom the Data Files or Software
are furnished to do so, provided that either (a) this copyright and permission notice appear with all copies of the
Data Files or Software, or (b) this copyright and permission notice appear in associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL
INDIRECT OR CONSEQUENTIAL DAMAGES, OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THE DATA FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall not be used in advertising or otherwise to
promote the sale, use or other dealings in these Data Files or Software without prior written authorization of the
copyright holder.
