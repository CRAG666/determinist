defmodule Library.MixProject do
  use Mix.Project

  def project do
    [app: :library, version: "0.1.0", elixir: "~> 1.18", deps: deps()]
  end

  def application do
    [extra_applications: [:logger], mod: {Library.Application, []}]
  end

  defp deps do
    [{:plug, "~> 1.18"}, {:bandit, "~> 1.6"}]
  end
end
