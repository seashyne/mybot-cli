import { useMemo, useState } from "react";
import type { ModelChoice, ProviderModels } from "../types";

type Props = {
  providers: ProviderModels[];
  current: ModelChoice | null;
  busy: boolean;
  onPick: (choice: ModelChoice) => void;
  onClose: () => void;
};

/// Searchable provider/model list shown under the header button.
export function ModelMenu({ providers, current, busy, onPick, onClose }: Props) {
  const [query, setQuery] = useState("");
  const rows = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return providers.flatMap((provider) =>
      provider.models
        .filter(
          (model) =>
            !needle || `${provider.name}/${model}`.toLowerCase().includes(needle),
        )
        .map((model) => ({ provider, model })),
    );
  }, [providers, query]);

  return (
    <div className="model-menu">
      <div className="model-menu-head">
        <input
          autoFocus
          className="model-search"
          placeholder="search provider or model"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <button className="ghost" onClick={onClose}>
          close
        </button>
      </div>
      <ul className="model-list">
        {rows.map(({ provider, model }) => {
          const active = current?.provider === provider.name && current?.model === model;
          return (
            <li key={`${provider.name}/${model}`}>
              <button
                className={active ? "model-row active" : "model-row"}
                disabled={!provider.ready || busy}
                onClick={() => onPick({ provider: provider.name, model })}
              >
                <span className="model-provider">{provider.name}</span>
                <span className="model-name">{model}</span>
                {!provider.ready ? <span className="model-note">no key</span> : null}
                {active ? <span className="model-note">current</span> : null}
              </button>
            </li>
          );
        })}
      </ul>
      {rows.length === 0 ? <p className="model-empty">no models match</p> : null}
    </div>
  );
}
