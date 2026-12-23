<script lang="ts">
  import OneTimeSecret from "../../components/OneTimeSecret.svelte";
  import { CodeBlock, Segmented } from "../../ui";

  interface Props {
    token: string;
  }
  let { token }: Props = $props();
  let platform = $state<"linux" | "windows" | "docker">("linux");
  const server = location.origin;
  const insecure = location.protocol === "http:";
  const source = "https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/agent";
  const code = $derived(
    {
      linux: `curl -fsSL ${source}/install-agent.sh -o install-agent.sh\nsudo sh install-agent.sh --server ${server}${insecure ? " --insecure-transport" : ""}`,
      windows: `# PowerShell as administrator\nInvoke-WebRequest ${source}/install-agent.ps1 -OutFile install-agent.ps1\npowershell -ExecutionPolicy Bypass -File .\\install-agent.ps1 -Server ${server}${insecure ? " -InsecureTransport" : ""}`,
      docker: `# Save the token as agent-token.txt next to this file, readable only by you.
services:
  monitorly-agent:
    image: ghcr.io/domin-studio/monitorly-agent:latest
    restart: unless-stopped
    environment:
      MONITORLY_AGENT_SERVER: ${server}
      MONITORLY_AGENT_TOKEN_FILE: /run/secrets/agent-token
    secrets:
      - agent-token
secrets:
  agent-token:
    file: ./agent-token.txt`,
    }[platform],
  );
</script>

<div class="stack">
  <OneTimeSecret label="Agent token" value={token} />
  <Segmented
    label="Platform"
    bind:value={platform}
    options={[
      { value: "linux", label: "Linux" },
      { value: "windows", label: "Windows" },
      { value: "docker", label: "Docker" },
    ]}
  />
  <CodeBlock
    {code}
    title={platform === "docker" ? "compose.yaml" : platform === "linux" ? "Shell" : "PowerShell"}
  />
  {#if platform !== "docker"}<p>
      The script asks for the token. Paste it when prompted, so it does not end up in your shell history.
    </p>{/if}
  <p class="muted small">
    The agent only makes outgoing connections. What it may check, for example containers, processes or
    scripts, is decided in the configuration file on that machine and cannot be changed from here.
  </p>
</div>
