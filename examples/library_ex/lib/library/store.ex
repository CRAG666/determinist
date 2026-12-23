defmodule Library.Store do
  use Agent

  def start_link(_), do: Agent.start_link(fn -> %Library{} end, name: __MODULE__)

  def available, do: Agent.get(__MODULE__, & &1.available)

  def reset, do: Agent.update(__MODULE__, fn _ -> %Library{} end)

  def apply(action) do
    Agent.get_and_update(__MODULE__, fn library ->
      case action.(library) do
        {:ok, updated} -> {:ok, updated}
        {:error, reason} -> {{:error, reason}, library}
      end
    end)
  end
end
