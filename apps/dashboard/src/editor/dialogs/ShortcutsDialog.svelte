<script lang="ts">
  import { Dialog } from "../../ui";

  let { open = $bindable(false) }: { open?: boolean } = $props();
  const mac = /Mac|iPhone|iPad/.test(navigator.platform);
  const mod = mac ? "⌘" : "Ctrl";
  const alt = mac ? "⌥" : "Alt";
  const GROUPS: { title: string; keys: [string[], string][] }[] = [
    {
      title: "On the page",
      keys: [
        [["↑", "↓"], "Select the previous or next element"],
        [["Enter"], "Edit the selected element"],
        [["Esc"], "Select the section around it, then nothing"],
        [[alt, "↑ ↓"], "Move up or down"],
        [[alt, "← →"], "Move to the column beside it"],
        [["Del"], "Delete"],
      ],
    },
    {
      title: "Anywhere",
      keys: [
        [[mod, "Z"], "Undo"],
        [[mod, "Shift", "Z"], "Redo"],
        [[mod, "C"], "Copy"],
        [[mod, "X"], "Cut"],
        [[mod, "V"], "Paste after the selection"],
        [[mod, "D"], "Duplicate"],
        [[mod, "S"], "Save now"],
        [[mod, "Shift", "P"], "Full preview"],
      ],
    },
    {
      title: "Panels",
      keys: [
        [["1"], "Add blocks"],
        [["2"], "Layers"],
        [["3"], "Theme"],
        [["4"], "Page settings"],
        [["5"], "Version history"],
        [["?"], "This list"],
      ],
    },
    {
      title: "Writing on the page",
      keys: [
        [[mod, "B"], "Bold"],
        [[mod, "I"], "Italic"],
        [[mod, "K"], "Link"],
        [["Esc"], "Finish"],
      ],
    },
  ];
</script>

<Dialog bind:open title="Keyboard shortcuts" size="lg">
  <div class="groups">
    {#each GROUPS as group (group.title)}
      <section>
        <h3>{group.title}</h3>
        <dl>
          {#each group.keys as [keys, text] (text)}
            <div>
              <dt>{text}</dt>
              <dd>
                {#each keys as key (key)}<kbd>{key}</kbd>{/each}
              </dd>
            </div>
          {/each}
        </dl>
      </section>
    {/each}
  </div>
</Dialog>

<style>
  .groups {
    columns: 2 260px;
    column-gap: var(--sp-6);
  }
  section {
    break-inside: avoid;
    padding-bottom: var(--sp-5);
  }
  h3 {
    margin-bottom: var(--sp-1);
  }
  dl > div {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-3);
    padding: 5px 0;
    font-size: var(--fs-sm);
  }
  dt {
    color: var(--text-2);
  }
  dd {
    display: flex;
    gap: 3px;
    flex: none;
  }
  kbd {
    min-width: 22px;
    padding: 1px 6px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    font-size: var(--fs-xs);
    text-align: center;
  }
</style>
