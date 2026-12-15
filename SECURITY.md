<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Security

## Report a vulnerability

Send each report of a vulnerability of Sophron to **security-reports@helsing.ai**. Do not open a
public issue, and do not publish the vulnerability before Helsing replies. To encrypt the report,
use the OpenPGP key that <https://helsing.ai/.well-known/security.txt> names.

Give this information in the report:

- The revision of Sophron: a commit hash or a release.
- The target: the board, the chip and the architecture layer.
- The manifest, or the part of it that is necessary to show the vulnerability.
- The steps that show the vulnerability, and the result that you saw.
- The effect: which security claim fails, for example an access past the grants of a task.

[Security](docs/book/src/concepts/security.md) states the security claim of Sophron, the attacker
model and the application conditions. A report about a part outside the claim, for example an
unlocked debug port, is still welcome, but it does not show a vulnerability of the claim.
