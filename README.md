<p align="center">
  <img src="assets/logo.svg" alt="hop" width="250">
</p>

<p align="center">Pick an SSH host and connect, with hosts from your deploy inventories.</p>

## Why hop exists

Working on a platform with many servers means typing long hostnames all day: `api-01.dev.acme.internal`, `queue-03.stg.acme.internal`, and the web server you only need once a month. The hosts are already listed somewhere, in the deploy inventories of every project, but not in your SSH config, so you copy them from YAML files or from memory.

So `hop` stays small and works with what you already have:

- **Your SSH config is the list.** hop reads `~/.ssh/config` and the files it includes, so `ssh`, `scp`, `rsync` and tab completion know the same hosts.
- **Deploy inventories fill it in.** `hop sync` writes the hosts from your projects' inventories to a file of its own, which your SSH config includes.
- **Profiles keep work and home apart.** `hop work` shows the servers of work, `hop home` the ones at home.
- **A few words are enough.** `hop dev api` connects straight away when only one host matches.
- **The hosts you use most come first.** No configuration, hop remembers.

## What it does

```
$ hop
? Host
> api-01.dev.acme.internal
  web-01.prd.acme.internal
  queue-01.stg.acme.internal
  legacy-web01                10.0.0.4
[type to filter, enter to connect, esc to cancel]

$ hop dev api
hop: ssh api-01.dev.acme.internal

$ hop prd queue
? Host  prd queue
> queue-01.prd.acme.internal
  queue-02.prd.acme.internal

$ hop sync
acme: 34 hosts written to ~/.ssh/config.d/acme
```

## Install

`hop` is built and tested on macOS and should work on Linux. It runs `ssh` from your `PATH`.

With [Homebrew](https://brew.sh), on macOS or Linux:

```sh
brew install delsinvg/tap/hop
```

`brew upgrade hop` picks up new releases.

Or build it yourself with Rust ([rustup.rs](https://rustup.rs)):

```sh
cargo install --git https://github.com/Delsinvg/hop
```

Or from a clone:

```sh
git clone https://github.com/Delsinvg/hop && cd hop
cargo install --path .
```

Both put `hop` in `~/.cargo/bin`, which rustup adds to your `PATH`.

## Configure

Without configuration, `hop` offers every host in your SSH config. Profiles, hidden hosts and inventories go in `~/.config/hop/config.toml`; every setting is optional.

```toml
hide = ["github.com", "gitlab.com"]   # hosts never to offer
default_profile = "work"              # the profile hop shows when you name none

[profiles.work]
hosts = ["legacy-*", "bastion"]       # patterns, as in the SSH config

[profiles.work.inventories]           # deploy inventories that hop sync reads
root = "~/code"
files = [
  "shop/deploy/inventory.yml",
  "billing/deploy/inventory.yml",
  "erp/.deployer/hosts.yaml",
]

[profiles.home]
hosts = ["nas", "garden"]
```

`XDG_CONFIG_HOME` moves the file, as usual.

### Include the synced hosts

`hop sync` writes to `~/.ssh/config.d/<profile>`. Add this line at the very top of `~/.ssh/config`, before any `Host` block, so `ssh` reads those files too:

```sshconfig
Include config.d/*
```

`hop sync` reminds you when the line is missing. It never changes your own SSH config.

### Open the list with one key

To get the list without typing `hop`, bind it to a key in `~/.zshrc`. With Ctrl-O:

```zsh
hop-widget() {
  BUFFER=hop
  zle accept-line
}
zle -N hop-widget
bindkey '^O' hop-widget
```

The key runs `hop` as if you typed it, so the connection lands in your shell history and `ssh` keeps the terminal as usual. Ctrl-O replaces zsh's rarely used `accept-line-and-down-history`; pick another key if you rely on it.

## How it works

### Profiles

A profile holds the hosts matching its `hosts` patterns, plus every host in its synced file. `hop` shows the `default_profile`, or all hosts without one; `hop <profile>` shows another and `hop --all` shows everything.

### Searching

Words after the profile filter the list, in any order: `hop dev api` and `hop api dev` find the same host. A word that some host contains literally filters literally, so `prd` never matches a host that merely has a p, r and d in it. Only a word no host contains, such as a typo, falls back to fuzzy matching.

`hop` connects without asking when you name a host exactly, or when exactly one host contains every word literally. A fuzzy match always shows the list first.

### Most used first

`hop` remembers how often and how recently you connected to each host in `~/.local/state/hop/history` (or under `XDG_STATE_HOME`). The list puts the highest score first: the number of visits times a weight for the last one, 16 within the hour, 8 within the day, 2 within the week and 1 after that. Once all visits add up to more than 1000, every count is halved, so old habits fade. Hosts you never used keep the order of your SSH config. Deleting the file starts over.

### Inventories

`hop sync` reads two inventory formats from [Deployer](https://deployer.org):

| Format | Hosts | Skipped |
|---|---|---|
| `deploy/inventory.yml` | under `hosts:` | entries without a domain name, such as `template-default` |
| `.deployer/hosts.yaml` | at the top level | entries starting with `.`, such as `.base` |

A host is its `hostname`, or its key when it has none. Hosts with only an IP address are left out. Anchors and `<<` merges are followed, also through chains, so a stage inherited from a template still counts. Every host is written once, with the projects and stages that use it as a comment:

```sshconfig
# Written by hop sync for the profile 'work'. Run hop sync again instead of editing this file.

# billing (staging), shop (staging)
Host web-01.stg.acme.internal
```

`hop sync` only overwrites files that start with that first line, so a file you wrote yourself is never replaced.

## Commands

| Command | What it does |
|---|---|
| `hop [profile] [words]` | Pick a host from a profile, filtered on the words, and connect |
| `hop --all [words]` | The same over every profile |
| `hop sync` | Write the hosts from each profile's inventories to `~/.ssh/config.d/<profile>` |

## Development

```sh
cargo test                    # unit tests, no real SSH config or servers needed
cargo clippy --all-targets    # lints
cargo fmt                     # formatting
```

| Module | Responsibility |
|---|---|
| `ssh_config` | read hosts from the SSH config, following `Include` |
| `config` | `~/.config/hop/config.toml`, profiles and hidden hosts |
| `selection` | choose between connecting straight away and showing the list |
| `search` | words in any order, literal before fuzzy |
| `picker` | the interactive list |
| `history` | how often and how recently each host was used |
| `inventory`, `sync` | read deploy inventories, write the synced files |

Tests use temporary folders with made-up hosts; they never touch your own SSH config.
