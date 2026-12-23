//! Providers Monitorly knows. Every feed listed here has been fetched and parsed; the ignored test
//! `every_catalogue_feed_is_readable` repeats that check.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct CatalogueEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub website: &'static str,
    /// A `format` understood by [`crate::Fetcher::fetch`].
    pub format: &'static str,
    pub urls: &'static [&'static str],
    /// The feed drops announcements once they are over, see [`crate::resolve_missing`].
    pub lists_current_only: bool,
    /// Domain suffixes of customer resources and of reverse DNS names.
    #[serde(skip)]
    pub domains: &'static [&'static str],
    /// Upper-case text that identifies the provider in the registration of its networks.
    #[serde(skip)]
    pub networks: &'static [&'static str],
}

macro_rules! entry {
    ($id:literal, $name:literal, $site:literal, $format:literal, current: $current:literal,
     [$($url:literal),+ $(,)?], domains: [$($d:literal),* $(,)?], networks: [$($n:literal),* $(,)?]) => {
        CatalogueEntry {
            id: $id, name: $name, website: $site, format: $format, urls: &[$($url),+],
            lists_current_only: $current, domains: &[$($d),*], networks: &[$($n),*],
        }
    };
}

static CATALOGUE: &[CatalogueEntry] = &[
    entry!("ovhcloud", "OVHcloud", "https://www.ovhcloud.com", "statuspage", current: true,
        [
            "https://public-cloud.status-ovhcloud.com/api/v2/summary.json",
            "https://bare-metal-servers.status-ovhcloud.com/api/v2/summary.json",
            "https://hosted-private-cloud.status-ovhcloud.com/api/v2/summary.json",
            "https://web-cloud.status-ovhcloud.com/api/v2/summary.json",
            "https://network.status-ovhcloud.com/api/v2/summary.json",
        ],
        domains: ["ovh.net", "ovh.ca", "ovh.us", "ovh.cloud", "ovhcloud.com", "kimsufi.com", "soyoustart.com"],
        networks: ["OVH"]),
    entry!("hetzner", "Hetzner", "https://www.hetzner.com", "atom", current: true,
        ["https://status.hetzner.com/en.atom"],
        domains: ["your-server.de", "your-objectstorage.com", "your-storagebox.de", "hetzner.com", "hetzner.de"],
        networks: ["HETZNER"]),
    entry!("digitalocean", "DigitalOcean", "https://www.digitalocean.com", "statuspage", current: true,
        ["https://status.digitalocean.com/api/v2/summary.json"],
        domains: ["ondigitalocean.app", "digitaloceanspaces.com", "digitalocean.com"],
        networks: ["DIGITALOCEAN"]),
    entry!("linode", "Akamai Cloud (Linode)", "https://www.linode.com", "statuspage", current: true,
        ["https://status.linode.com/api/v2/summary.json"],
        domains: ["linodeusercontent.com", "linodeobjects.com", "linode.com"],
        networks: ["LINODE"]),
    entry!("vultr", "Vultr", "https://www.vultr.com", "vultr", current: true,
        ["https://status.vultr.com/alerts.json", "https://status.vultr.com/status.json"],
        domains: ["vultrusercontent.com", "vultrobjects.com", "vultr.com"],
        networks: ["VULTR"]),
    entry!("scaleway", "Scaleway", "https://www.scaleway.com", "statuspage", current: true,
        ["https://status.scaleway.com/api/v2/summary.json"],
        domains: ["scw.cloud", "poneytelecom.eu", "dedibox.fr", "scaleway.com", "online.net"],
        networks: ["SCALEWAY", "ONLINE SAS", "ONLINESAS"]),
    entry!("aws", "Amazon Web Services", "https://aws.amazon.com", "aws", current: true,
        ["https://health.aws.amazon.com/public/currentevents"],
        domains: ["amazonaws.com", "amazonaws.com.cn", "cloudfront.net", "awsglobalaccelerator.com", "elasticbeanstalk.com", "awsapprunner.com", "amplifyapp.com"],
        networks: ["AMAZON"]),
    entry!("azure", "Microsoft Azure", "https://azure.microsoft.com", "rss", current: true,
        ["https://rssfeed.azure.status.microsoft/en-us/status/feed/"],
        domains: ["cloudapp.azure.com", "azurewebsites.net", "cloudapp.net", "windows.net", "azureedge.net", "azurefd.net", "trafficmanager.net", "azurestaticapps.net", "azurecontainerapps.io"],
        networks: ["MSFT", "MICROSOFT"]),
    entry!("gcp", "Google Cloud", "https://cloud.google.com", "gcp", current: false,
        ["https://status.cloud.google.com/incidents.json"],
        domains: ["bc.googleusercontent.com", "run.app", "appspot.com", "cloudfunctions.net", "web.app", "firebaseapp.com"],
        // Google registers its cloud ranges separately from those of its own services.
        networks: ["GOOGL-2", "GOOGLE-CLOUD"]),
    entry!("oracle", "Oracle Cloud", "https://www.oracle.com/cloud/", "rss", current: false,
        ["https://ocistatus.oraclecloud.com/api/v2/incident-summary.rss"],
        domains: ["oraclecloud.com", "oraclevcn.com", "oraclecloudapps.com"],
        networks: ["ORACLE"]),
    entry!("ionos", "IONOS Cloud", "https://cloud.ionos.com", "statuspage", current: true,
        ["https://status.ionos.cloud/api/v2/summary.json"],
        domains: ["ionos.cloud", "ionos.com", "profitbricks.com"],
        networks: ["IONOS", "PROFITBRICKS"]),
    entry!("upcloud", "UpCloud", "https://upcloud.com", "statuspage", current: true,
        ["https://status.upcloud.com/api/v2/summary.json"],
        domains: ["upcloud.host", "upcloudlb.com", "upcloudobjects.com"],
        networks: ["UPCLOUD"]),
    entry!("cloudflare", "Cloudflare", "https://www.cloudflare.com", "statuspage", current: true,
        ["https://www.cloudflarestatus.com/api/v2/summary.json"],
        domains: ["cdn.cloudflare.net", "pages.dev", "workers.dev", "r2.dev", "cloudflare.com"],
        networks: ["CLOUDFLARE"]),
    entry!("akamai", "Akamai", "https://www.akamai.com", "statuspage", current: true,
        ["https://www.akamaistatus.com/api/v2/summary.json"],
        domains: ["akamaiedge.net", "akamai.net", "edgekey.net", "edgesuite.net", "akamaized.net", "akamaitechnologies.com"],
        networks: ["AKAMAI"]),
    entry!("bunny", "bunny.net", "https://bunny.net", "statuspage", current: true,
        ["https://status.bunny.net/api/v2/summary.json"],
        domains: ["b-cdn.net", "bunny.run"],
        networks: ["BUNNYWAY"]),
    entry!("github", "GitHub", "https://github.com", "statuspage", current: true,
        ["https://www.githubstatus.com/api/v2/summary.json"],
        domains: ["github.io", "github.com", "githubusercontent.com"],
        networks: ["GITHUB"]),
    entry!("vercel", "Vercel", "https://vercel.com", "statuspage", current: true,
        ["https://www.vercel-status.com/api/v2/summary.json"],
        domains: ["vercel.app", "vercel-dns.com", "now.sh"],
        networks: ["VERCEL"]),
    entry!("netlify", "Netlify", "https://www.netlify.com", "statuspage", current: true,
        ["https://www.netlifystatus.com/api/v2/summary.json"],
        domains: ["netlify.app", "netlify.com", "netlifyglobalcdn.com"],
        networks: ["NETLIFY"]),
    entry!("flyio", "Fly.io", "https://fly.io", "statuspage", current: true,
        ["https://status.flyio.net/api/v2/summary.json"],
        domains: ["fly.dev", "flyio.net"],
        networks: ["FLYIO", "FLY.IO"]),
    entry!("render", "Render", "https://render.com", "statuspage", current: true,
        ["https://status.render.com/api/v2/summary.json"],
        domains: ["onrender.com"],
        networks: []),
    entry!("supabase", "Supabase", "https://supabase.com", "statuspage", current: true,
        ["https://status.supabase.com/api/v2/summary.json"],
        domains: ["supabase.co"],
        networks: []),
    entry!("mongodb", "MongoDB Atlas", "https://www.mongodb.com", "statuspage", current: true,
        ["https://status.mongodb.com/api/v2/summary.json"],
        domains: ["mongodb.net"],
        networks: []),
    entry!("hostinger", "Hostinger", "https://www.hostinger.com", "statuspage", current: true,
        ["https://statuspage.hostinger.com/api/v2/summary.json"],
        domains: ["hstgr.cloud", "hstgr.io", "hostingersite.com", "hostinger.com", "hostinger.io"],
        networks: ["HOSTINGER"]),
    entry!("kinsta", "Kinsta", "https://kinsta.com", "statuspage", current: true,
        ["https://status.kinsta.com/api/v2/summary.json"],
        domains: ["kinsta.cloud", "kinsta.app", "kinsta.page"],
        networks: []),
    entry!("gandi", "Gandi", "https://www.gandi.net", "statuspage", current: true,
        ["https://status.gandi.net/api/v2/summary.json"],
        domains: ["gandi.net", "gandi.ws"],
        networks: ["GANDI"]),
    entry!("godaddy", "GoDaddy", "https://www.godaddy.com", "statuspage", current: true,
        ["https://status.godaddy.com/api/v2/summary.json"],
        domains: ["secureserver.net", "godaddysites.com"],
        networks: ["GO-DADDY", "GODADDY"]),
];

pub fn catalogue() -> &'static [CatalogueEntry] {
    CATALOGUE
}

pub fn entry(provider_id: &str) -> Option<&'static CatalogueEntry> {
    CATALOGUE.iter().find(|e| e.id == provider_id)
}
