# Third-party notices

These notices cover the third-party components used to build switchboard 0.1.1 for Windows x64 (`x86_64-pc-windows-msvc`). Each license applies to the material identified with it.

## Rust packages

The tables list the Windows dependencies from `Cargo.lock`. For packages with a choice of licenses, this distribution uses the MIT option. The Unicode data in `unicode-ident` also carries the Unicode License v3. Where the upstream MIT file omits a copyright line, the table credits the package authors or contributors.

### Application dependencies

| Crate | Version | Copyright notice or credit |
| --- | --- | --- |
| [itoa](https://github.com/dtolnay/itoa) | 1.0.19 | David Tolnay |
| [log](https://github.com/rust-lang/log) | 0.4.35 | Copyright (c) 2014 The Rust Project Developers |
| [memchr](https://github.com/BurntSushi/memchr) | 2.8.4 | Copyright (c) 2015 Andrew Gallant |
| [raw-window-handle](https://github.com/rust-windowing/raw-window-handle) | 0.6.2 | Copyright (c) 2019 Osspial |
| [rfd](https://github.com/PolyMeilex/rfd) | 0.17.2 | Copyright (c) 2022 Bartłomiej Maryńczak |
| [serde](https://github.com/serde-rs/serde) | 1.0.230 | Erick Tryzelaar, David Tolnay |
| [serde_core](https://github.com/serde-rs/serde) | 1.0.230 | Erick Tryzelaar, David Tolnay |
| [serde_json](https://github.com/serde-rs/json) | 1.0.157 | serde_json contributors |
| [windows-link](https://github.com/microsoft/windows-rs) | 0.2.1 | Copyright (c) Microsoft Corporation. |
| [windows-sys](https://github.com/microsoft/windows-rs) | 0.61.2 | Copyright (c) Microsoft Corporation. |
| [zmij](https://github.com/dtolnay/zmij) | 1.0.23 | David Tolnay |

The source files in `log` also credit The Rust Project Developers, 2014–2015.

### Build tools and procedural macros

These packages run during compilation. Users do not need to install them.

| Crate | Version | Copyright notice or credit |
| --- | --- | --- |
| [cc](https://github.com/rust-lang/cc-rs) | 1.13.0 | Copyright (c) 2014 Alex Crichton |
| [cfg-if](https://github.com/rust-lang/cfg-if) | 1.0.5 | Copyright (c) 2014 Alex Crichton |
| [embed-resource](https://github.com/nabijaczleweli/rust-embed-resource) | 3.0.12 | Copyright (c) 2017 nabijaczleweli |
| [find-msvc-tools](https://github.com/rust-lang/cc-rs) | 0.1.17 | Copyright (c) 2014 Alex Crichton |
| [libc](https://github.com/rust-lang/libc) | 0.2.191 | Copyright (c) The Rust Project Developers |
| [proc-macro2](https://github.com/dtolnay/proc-macro2) | 1.0.107 | David Tolnay, Alex Crichton |
| [quote](https://github.com/dtolnay/quote) | 1.0.47 | David Tolnay |
| [rustc_version](https://github.com/djc/rustc-version-rs) | 0.4.1 | Copyright (c) 2016 The Rust Project Developers |
| [semver](https://github.com/dtolnay/semver) | 1.0.28 | David Tolnay |
| [serde_derive](https://github.com/serde-rs/serde) | 1.0.230 | Erick Tryzelaar, David Tolnay |
| [serde_spanned](https://github.com/toml-rs/toml) | 1.1.3 | Copyright (c) Individual contributors |
| [shlex](https://github.com/comex/rust-shlex) | 2.0.1 | Copyright (c) 2015 Nicholas Allegra (comex). |
| [syn](https://github.com/dtolnay/syn) | 3.0.10 | David Tolnay |
| [toml](https://github.com/toml-rs/toml) | 1.2.3+spec-1.1.0 | Copyright (c) Individual contributors |
| [toml_datetime](https://github.com/toml-rs/toml) | 1.1.3+spec-1.1.0 | Copyright (c) Individual contributors |
| [toml_parser](https://github.com/toml-rs/toml) | 1.1.7+spec-1.1.0 | Copyright (c) Individual contributors |
| [toml_writer](https://github.com/toml-rs/toml) | 1.2.0+spec-1.1.0 | Copyright (c) Individual contributors |
| [unicode-ident](https://github.com/dtolnay/unicode-ident) | 1.0.27 | David Tolnay |
| [vswhom](https://github.com/nabijaczleweli/vswhom.rs) | 0.1.0 | Copyright (c) 2019 nabijaczleweli |
| [vswhom-sys](https://github.com/nabijaczleweli/vswhom-sys.rs) | 0.1.3 | Copyright (c) 2019 nabijaczleweli |
| [winnow](https://github.com/winnow-rs/winnow) | 1.0.5 | winnow contributors |
| [winreg](https://github.com/gentoo90/winreg-rs) | 0.56.0 | Copyright (c) 2015 Igor Shaula |

Additional source credits include the winapi-rs developers (2015–2017) and The Rust Project Developers (2015) in `find-msvc-tools`, rustc-version-rs developers (2016) in `rustc_version`, Serde Developers (2017) in `toml`, and Igor Shaula (2017, 2023, 2026) in `winreg`.

## Rust standard library

The Windows build uses the [Rust 1.92.0 standard library](https://github.com/rust-lang/rust/tree/1.92.0/library). The following MIT credits come from the toolchain's `COPYRIGHT-library.html`. The core Unicode tables carry the Unicode License v3.

| Component | Copyright notice |
| --- | --- |
| Rust standard library | Copyright (c) [The Rust Project Developers](https://thanks.rust-lang.org/) |
| `library/backtrace` | Copyright (c) 2014 Alex Crichton and The Rust Project Developers |
| `library/std/src/sync/mpmc` | Copyright (c) 2019 The Crossbeam Project Developers and The Rust Project Developers |
| cfg-if 1.0.1 and rustc-demangle 0.1.26 | Copyright (c) 2014 Alex Crichton |
| hashbrown 0.15.5 | Copyright (c) 2016 Amanieu d'Antras |
| windows-sys 0.59.0, windows-targets 0.52.6 and windows_x86_64_msvc 0.52.6 | Copyright (c) Microsoft Corporation. |

## Windows runtime and interface assets

The executable statically links portions of the Microsoft Visual C++ runtime and Universal CRT. Copyright (c) Microsoft Corporation. All rights reserved. The x64 string routines include code bearing the notice “Copyright (C) 2009-2010 Intel Corporation.” That code carries Apache-2.0 WITH LLVM-exception.

Windows provides Segoe UI, Consolas and Segoe Fluent Icons at runtime. The distribution includes no font files. The script `tools/icon.ps1` draws the original switchboard icon used by the application and the system tray.

## MIT License

The copyright notices and credits above accompany this shared permission notice.

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Unicode License v3

The first copyright line covers the `unicode-ident` data. The second covers Rust's `library/core/src/unicode/unicode_data.rs`. Both files use the same permission terms.

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2023 Unicode, Inc.
Copyright © 1991-2024 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```

## Apache License 2.0 with LLVM exception

```text
                              Apache License
                        Version 2.0, January 2004
                     http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

   "License" shall mean the terms and conditions for use, reproduction,
   and distribution as defined by Sections 1 through 9 of this document.

   "Licensor" shall mean the copyright owner or entity authorized by
   the copyright owner that is granting the License.

   "Legal Entity" shall mean the union of the acting entity and all
   other entities that control, are controlled by, or are under common
   control with that entity. For the purposes of this definition,
   "control" means (i) the power, direct or indirect, to cause the
   direction or management of such entity, whether by contract or
   otherwise, or (ii) ownership of fifty percent (50%) or more of the
   outstanding shares, or (iii) beneficial ownership of such entity.

   "You" (or "Your") shall mean an individual or Legal Entity
   exercising permissions granted by this License.

   "Source" form shall mean the preferred form for making modifications,
   including but not limited to software source code, documentation
   source, and configuration files.

   "Object" form shall mean any form resulting from mechanical
   transformation or translation of a Source form, including but
   not limited to compiled object code, generated documentation,
   and conversions to other media types.

   "Work" shall mean the work of authorship, whether in Source or
   Object form, made available under the License, as indicated by a
   copyright notice that is included in or attached to the work
   (an example is provided in the Appendix below).

   "Derivative Works" shall mean any work, whether in Source or Object
   form, that is based on (or derived from) the Work and for which the
   editorial revisions, annotations, elaborations, or other modifications
   represent, as a whole, an original work of authorship. For the purposes
   of this License, Derivative Works shall not include works that remain
   separable from, or merely link (or bind by name) to the interfaces of,
   the Work and Derivative Works thereof.

   "Contribution" shall mean any work of authorship, including
   the original version of the Work and any modifications or additions
   to that Work or Derivative Works thereof, that is intentionally
   submitted to Licensor for inclusion in the Work by the copyright owner
   or by an individual or Legal Entity authorized to submit on behalf of
   the copyright owner. For the purposes of this definition, "submitted"
   means any form of electronic, verbal, or written communication sent
   to the Licensor or its representatives, including but not limited to
   communication on electronic mailing lists, source code control systems,
   and issue tracking systems that are managed by, or on behalf of, the
   Licensor for the purpose of discussing and improving the Work, but
   excluding communication that is conspicuously marked or otherwise
   designated in writing by the copyright owner as "Not a Contribution."

   "Contributor" shall mean Licensor and any individual or Legal Entity
   on behalf of whom a Contribution has been received by Licensor and
   subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare Derivative Works of,
   publicly display, publicly perform, sublicense, and distribute the
   Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   (except as stated in this section) patent license to make, have made,
   use, offer to sell, sell, import, and otherwise transfer the Work,
   where such license applies only to those patent claims licensable
   by such Contributor that are necessarily infringed by their
   Contribution(s) alone or by combination of their Contribution(s)
   with the Work to which such Contribution(s) was submitted. If You
   institute patent litigation against any entity (including a
   cross-claim or counterclaim in a lawsuit) alleging that the Work
   or a Contribution incorporated within the Work constitutes direct
   or contributory patent infringement, then any patent licenses
   granted to You under this License for that Work shall terminate
   as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the
   Work or Derivative Works thereof in any medium, with or without
   modifications, and in Source or Object form, provided that You
   meet the following conditions:

   (a) You must give any other recipients of the Work or
       Derivative Works a copy of this License; and

   (b) You must cause any modified files to carry prominent notices
       stating that You changed the files; and

   (c) You must retain, in the Source form of any Derivative Works
       that You distribute, all copyright, patent, trademark, and
       attribution notices from the Source form of the Work,
       excluding those notices that do not pertain to any part of
       the Derivative Works; and

   (d) If the Work includes a "NOTICE" text file as part of its
       distribution, then any Derivative Works that You distribute must
       include a readable copy of the attribution notices contained
       within such NOTICE file, excluding those notices that do not
       pertain to any part of the Derivative Works, in at least one
       of the following places: within a NOTICE text file distributed
       as part of the Derivative Works; within the Source form or
       documentation, if provided along with the Derivative Works; or,
       within a display generated by the Derivative Works, if and
       wherever such third-party notices normally appear. The contents
       of the NOTICE file are for informational purposes only and
       do not modify the License. You may add Your own attribution
       notices within Derivative Works that You distribute, alongside
       or as an addendum to the NOTICE text from the Work, provided
       that such additional attribution notices cannot be construed
       as modifying the License.

   You may add Your own copyright statement to Your modifications and
   may provide additional or different license terms and conditions
   for use, reproduction, or distribution of Your modifications, or
   for any such Derivative Works as a whole, provided Your use,
   reproduction, and distribution of the Work otherwise complies with
   the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise,
   any Contribution intentionally submitted for inclusion in the Work
   by You to the Licensor shall be under the terms and conditions of
   this License, without any additional terms or conditions.
   Notwithstanding the above, nothing herein shall supersede or modify
   the terms of any separate license agreement you may have executed
   with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
   names, trademarks, service marks, or product names of the Licensor,
   except as required for reasonable and customary use in describing the
   origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or
   agreed to in writing, Licensor provides the Work (and each
   Contributor provides its Contributions) on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
   implied, including, without limitation, any warranties or conditions
   of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
   PARTICULAR PURPOSE. You are solely responsible for determining the
   appropriateness of using or redistributing the Work and assume any
   risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory,
   whether in tort (including negligence), contract, or otherwise,
   unless required by applicable law (such as deliberate and grossly
   negligent acts) or agreed to in writing, shall any Contributor be
   liable to You for damages, including any direct, indirect, special,
   incidental, or consequential damages of any character arising as a
   result of this License or out of the use or inability to use the
   Work (including but not limited to damages for loss of goodwill,
   work stoppage, computer failure or malfunction, or any and all
   other commercial damages or losses), even if such Contributor
   has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing
   the Work or Derivative Works thereof, You may choose to offer,
   and charge a fee for, acceptance of support, warranty, indemnity,
   or other liability obligations and/or rights consistent with this
   License. However, in accepting such obligations, You may act only
   on Your own behalf and on Your sole responsibility, not on behalf
   of any other Contributor, and only if You agree to indemnify,
   defend, and hold each Contributor harmless for any liability
   incurred by, or claims asserted against, such Contributor by reason
   of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work.

   To apply the Apache License to your work, attach the following
   boilerplate notice, with the fields enclosed by brackets "[]"
   replaced with your own identifying information. (Don't include
   the brackets!)  The text should be enclosed in the appropriate
   comment syntax for the file format. We also recommend that a
   file or class name and description of purpose be included on the
   same "printed page" as the copyright notice for easier
   identification within third-party archives.

Copyright [yyyy] [name of copyright owner]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.

---- LLVM Exceptions to the Apache 2.0 License ----

   As an exception, if, as a result of your compiling your source code, portions
   of this Software are embedded into an Object form of such source code, you
   may redistribute such embedded portions in such Object form without complying
   with the conditions of Sections 4(a), 4(b) and 4(d) of the License.

   In addition, if you combine or link compiled forms of this Software with
   software that is licensed under the GPLv2 ("Combined Software") and if a
   court of competent jurisdiction determines that the patent provision (Section
   3), the indemnity provision (Section 9) or other Section of the License
   conflicts with the conditions of the GPLv2, you may retroactively and
   prospectively choose to deem waived or otherwise exclude such Section(s) of
   the License, but only in their entirety and only with respect to the Combined
   Software.
```
