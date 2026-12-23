defmodule Library.Application do
  use Application

  def start(_type, _args) do
    server =
      case Application.fetch_env!(:library, :port) do
        nil -> []
        port -> [{Bandit, plug: Library.Api, port: port}]
      end

    Supervisor.start_link([Library.Store | server], strategy: :one_for_one)
  end
end
