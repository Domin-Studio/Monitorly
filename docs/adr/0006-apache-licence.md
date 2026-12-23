# 0006: Apache-2.0 as the licence

**Context.** The candidates were MIT, Apache-2.0 and AGPL-3.0. The AGPL would oblige anyone who offers a changed version as a service to
publish the changes.

**Decision.** Apache-2.0.

**Reasons.**
- Companies can use, change and extend Monitorly without a legal review of copyleft terms. Several rule out the AGPL altogether.
- Unlike MIT, it includes a patent licence and says that contributions come under the same terms, so no separate agreement is needed.
- Plugins can have any licence.
- It is compatible with the licences of the libraries used; `cargo deny` checks this in CI.

**Consequences.** Someone may sell a modified Monitorly without giving anything back. The licence does not cover the name and logo; see the
[brand guidelines](../brand.md).
