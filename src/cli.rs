use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "hop",
    version,
    args_conflicts_with_subcommands = true,
    about = "Pick an SSH host and connect",
    after_help = "hop lists the hosts in ~/.ssh/config, including the files it Includes, and runs ssh with the one you pick. The hosts you use most, and most recently, come first (remembered in ~/.local/state/hop/history). Search words match in any order; when exactly one host contains all of them, or you name a host exactly, hop connects straight away.\n\nConfiguration (~/.config/hop/config.toml, every setting optional):\n  hide = [\"github.com\"]            hosts never to offer\n  default_profile = \"work\"         the profile hop shows when you name none\n\n  [profiles.work]\n  hosts = [\"*.example.internal\"]   patterns, as in the SSH config, of the hosts in this profile\n\n  [profiles.work.inventories]      deploy inventories that hop sync reads for this profile\n  root = \"~/code\"\n  files = [\"shop/deploy/inventory.yml\", \"api/.deployer/hosts.yaml\"]\n\nExamples:\n  hop                    the hosts of the default profile, or all of them\n  hop home               only the hosts of the profile 'home'\n  hop work prd           the profile 'work', filtered on 'prd'\n  hop dev api            straight to the only host with both 'dev' and 'api' in its name\n  hop garden             straight to the host 'garden'\n  hop --all              the hosts of every profile\n  hop sync               refresh the hosts from the inventories"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    #[arg(
        short,
        long,
        help = "Offer the hosts of every profile, ignoring default_profile"
    )]
    pub all: bool,

    #[arg(
        trailing_var_arg = true,
        help = "A profile, a search term, or a profile followed by a search term"
    )]
    pub words: Vec<String>,
}

#[derive(Subcommand)]
pub enum Command {
    #[command(
        about = "Write the hosts from each profile's inventories to ~/.ssh/config.d/<profile>",
        after_help = "Every host in those files belongs to its profile. ~/.ssh/config has to include them, with this line at the top:\n  Include config.d/*"
    )]
    Sync,
}
