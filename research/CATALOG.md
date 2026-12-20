# Inventory of Git v2.56.1

This census counts every tracked leaf path in the Git superproject at `03b41523c576f26ad34085378717a0c1b287470f`. A symlink counts once. A submodule counts as its recorded gitlink. The scope includes tests and documentation. Counts describe the tree and the command taxonomy. The [research report](README.md) identifies the implementation paths inspected in detail.

| Path group | Entries | Purpose |
| --- | ---: | --- |
| `.github` | 7 | Upstream workflow and contribution configuration. |
| `(root files)` | 530 | CLI dispatcher, shared C subsystems, build entry points, packaging and repository metadata. |
| `bin-wrappers` | 3 | Build-tree executable wrappers. |
| `block-sha1` | 2 | Object identity dependency. |
| `builtin` | 130 | Implementations of built-in commands. Multiple commands can share one file. |
| `ci` | 20 | Build, platform and test orchestration. |
| `compat` | 107 | Platform, compiler and library adapters, including Windows process and path handling. |
| `compiler-tricks` | 1 | Build-time compiler behavior probe. |
| `contrib` | 90 | Optional integrations and developer, shell and editor tooling. |
| `Documentation` | 987 | Reference manuals, guides, protocol and on-disk format specifications, release notes. |
| `ewah` | 6 | Compressed bitmap representation used by object reachability indexes. |
| `git-gui` | 88 | Tcl/Tk graphical client and translations. |
| `gitk-git` | 25 | Tcl/Tk history viewer. |
| `gitweb` | 18 | Web repository browser and assets. |
| `mergetools` | 24 | Drivers for external merge and diff programs. |
| `negotiator` | 6 | Fetch negotiation strategies for identifying common history. |
| `odb` | 14 | Loose, packed and in-memory object sources, transactions and streaming. |
| `oss-fuzz` | 12 | Upstream robustness test entry points. |
| `perl` | 31 | Perl module support for scripts and optional tools. |
| `po` | 28 | Translations and message catalogs. |
| `refs` | 9 | Reference storage backends, caches and iterators. |
| `reftable` | 41 | Table storage used by an optional reference backend. |
| `sha1` | 1 | Object identity dependency. |
| `sha1collisiondetection` | 1 | One gitlink to a separate upstream repository. Counted at the superproject boundary. |
| `sha1dc` | 6 | Object identity dependency integration. |
| `sha256` | 5 | Object identity dependency. |
| `src` | 7 | Rust modules and build glue in upstream Git. |
| `subprojects` | 8 | Meson dependency wraps and GUI integration files. |
| `t` | 2554 | Functional suites, helper programs, unit tests, performance tests and fixtures. |
| `templates` | 21 | Default repository template files and sample hooks. |
| `tools` | 43 | Generators, portability checks and development tooling. |
| `trace2` | 22 | Structured tracing, regions and output targets. |
| `xdiff` | 15 | Text comparison and merge primitives. |
| **Total** | **4862** | |

## Command and interface catalog

The first category in upstream’s `command-list.txt` determines each group below. Names preserve the upstream spelling. The unusual entry `git-stage` has only the completion attribute. Three additional categories describe manual pages and formats. Their contents appear separately at the end.

### Primary commands (46)

`git-add`, `git-am`, `git-archive`, `git-backfill`, `git-bisect`, `git-branch`, `git-bundle`, `git-checkout`, `git-cherry-pick`, `git-citool`, `git-clean`, `git-clone`, `git-commit`, `git-describe`, `git-diff`, `git-fetch`, `git-format-patch`, `git-gc`, `git-grep`, `git-gui`, `git-history`, `git-init`, `git-log`, `git-maintenance`, `git-merge`, `git-mv`, `git-notes`, `git-pull`, `git-push`, `git-range-diff`, `git-rebase`, `git-reset`, `git-restore`, `git-revert`, `git-rm`, `git-shortlog`, `git-show`, `git-sparse-checkout`, `git-stash`, `git-status`, `git-submodule`, `git-switch`, `git-tag`, `git-worktree`, `gitk`, `scalar`.

### Additional commands that change state (12)

`git-config`, `git-fast-export`, `git-fast-import`, `git-filter-branch`, `git-mergetool`, `git-pack-refs`, `git-prune`, `git-reflog`, `git-refs`, `git-remote`, `git-repack`, `git-replace`.

### Additional inspection commands (17)

`git-annotate`, `git-blame`, `git-bugreport`, `git-count-objects`, `git-diagnose`, `git-difftool`, `git-fsck`, `git-help`, `git-instaweb`, `git-merge-tree`, `git-rerere`, `git-show-branch`, `git-verify-commit`, `git-verify-tag`, `git-version`, `git-whatchanged`, `gitweb`.

### Import and foreign-system integration (10)

`git-archimport`, `git-cvsexportcommit`, `git-cvsimport`, `git-cvsserver`, `git-imap-send`, `git-p4`, `git-quiltimport`, `git-request-pull`, `git-send-email`, `git-svn`.

### Low-level mutation commands (20)

`git-apply`, `git-checkout-index`, `git-commit-graph`, `git-commit-tree`, `git-hash-object`, `git-index-pack`, `git-merge-file`, `git-merge-index`, `git-mktag`, `git-mktree`, `git-multi-pack-index`, `git-pack-objects`, `git-prune-packed`, `git-read-tree`, `git-replay`, `git-symbolic-ref`, `git-unpack-objects`, `git-update-index`, `git-update-ref`, `git-write-tree`.

### Low-level inspection commands (25)

`git-cat-file`, `git-cherry`, `git-diff-files`, `git-diff-index`, `git-diff-pairs`, `git-diff-tree`, `git-for-each-ref`, `git-for-each-repo`, `git-format-rev`, `git-get-tar-commit-id`, `git-last-modified`, `git-ls-files`, `git-ls-remote`, `git-ls-tree`, `git-merge-base`, `git-name-rev`, `git-pack-redundant`, `git-repo`, `git-rev-list`, `git-rev-parse`, `git-show-index`, `git-show-ref`, `git-unpack-file`, `git-var`, `git-verify-pack`.

### Repository synchronization (5)

`git-daemon`, `git-fetch-pack`, `git-http-backend`, `git-send-pack`, `git-update-server-info`.

### Synchronization helpers (6)

`git-http-fetch`, `git-http-push`, `git-receive-pack`, `git-shell`, `git-upload-archive`, `git-upload-pack`.

### Other helpers (19)

`git-check-attr`, `git-check-ignore`, `git-check-mailmap`, `git-check-ref-format`, `git-column`, `git-credential`, `git-credential-cache`, `git-credential-store`, `git-fmt-merge-msg`, `git-hook`, `git-interpret-trailers`, `git-mailinfo`, `git-mailsplit`, `git-merge-one-file`, `git-patch-id`, `git-sh-i18n`, `git-sh-setup`, `git-stripspace`, `git-url-parse`.

### Completion-only classification (1)

`git-stage`.

### Guides (14)

`gitcore-tutorial`, `gitcredentials`, `gitcvs-migration`, `gitdatamodel`, `gitdiffcore`, `giteveryday`, `gitfaq`, `gitglossary`, `gitnamespaces`, `gitremote-helpers`, `gitsubmodules`, `gittutorial`, `gittutorial-2`, `gitworkflows`.

### User interfaces and files (8)

`gitattributes`, `gitcli`, `githooks`, `gitignore`, `gitmailmap`, `gitmodules`, `gitrepository-layout`, `gitrevisions`.

### Developer interfaces and formats (11)

`gitformat-bundle`, `gitformat-chunk`, `gitformat-commit-graph`, `gitformat-index`, `gitformat-pack`, `gitformat-signature`, `gitprotocol-capabilities`, `gitprotocol-common`, `gitprotocol-http`, `gitprotocol-pack`, `gitprotocol-v2`.

## Reproduce the census

From the upstream clone, the first command lists the paths underlying the table. The second prints the source of the catalog. Both work with Git for Windows, Linux or macOS.

```console
git ls-tree -r 03b41523c576f26ad34085378717a0c1b287470f
git show 03b41523c576f26ad34085378717a0c1b287470f:command-list.txt
```
