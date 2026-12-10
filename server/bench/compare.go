package main

import (
	"encoding/json"
	"fmt"
	"os"
)

func runCompare(args []string) error {
	if len(args) != 2 {
		return fmt.Errorf("compare needs exactly two results files")
	}
	left, err := readResults(args[0])
	if err != nil {
		return err
	}
	right, err := readResults(args[1])
	if err != nil {
		return err
	}
	leftByName := scenariosByName(left)
	rightByName := scenariosByName(right)

	var order []string
	seen := map[string]bool{}
	for _, sc := range left.Scenarios {
		if !seen[sc.Name] {
			seen[sc.Name] = true
			order = append(order, sc.Name)
		}
	}
	for _, sc := range right.Scenarios {
		if !seen[sc.Name] {
			seen[sc.Name] = true
			order = append(order, sc.Name)
		}
	}

	fmt.Printf("### %s vs %s\n\n", left.Target, right.Target)
	fmt.Println("| scenario | node rps | go rps | rps go/node | node p50 ms | go p50 ms | node p99 ms | go p99 ms | node CPU ms/req | go CPU ms/req | CPU go/node |")
	fmt.Println("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|")
	for _, name := range order {
		node, hasNode := leftByName[name]
		goRes, hasGo := rightByName[name]
		if !hasNode || !hasGo || node.Skipped || goRes.Skipped {
			reason := "missing"
			if hasNode && node.Skipped {
				reason = "node skipped"
			}
			if hasGo && goRes.Skipped {
				reason = "go skipped"
			}
			fmt.Printf("| %s | - | - | - | - | - | - | - | - | - | %s |\n", name, reason)
			continue
		}
		fmt.Printf("| %s | %.0f | %.0f | %s | %.2f | %.2f | %.2f | %.2f | %.3f | %.3f | %s |\n",
			name,
			node.RequestsPerSecond, goRes.RequestsPerSecond, ratio(goRes.RequestsPerSecond, node.RequestsPerSecond),
			node.LatencyMS.P50MS, goRes.LatencyMS.P50MS,
			node.LatencyMS.P99MS, goRes.LatencyMS.P99MS,
			node.CPUMillisecondsPerRequest, goRes.CPUMillisecondsPerRequest,
			ratio(goRes.CPUMillisecondsPerRequest, node.CPUMillisecondsPerRequest),
		)
	}

	fmt.Println()
	fmt.Println("| memory | node | go | go/node |")
	fmt.Println("|---|---:|---:|---:|")
	printMemoryRow("idle RSS MiB", left.Memory.IdleRSSBytes, right.Memory.IdleRSSBytes)
	printMemoryRow("peak RSS MiB", left.Memory.PeakRSSBytes, right.Memory.PeakRSSBytes)
	printMemoryRow("final RSS MiB", left.Memory.FinalRSSBytes, right.Memory.FinalRSSBytes)
	printMemoryRow("final HWM MiB", left.Memory.FinalHWMBytes, right.Memory.FinalHWMBytes)
	return nil
}

func readResults(path string) (resultsFile, error) {
	var results resultsFile
	raw, err := os.ReadFile(path)
	if err != nil {
		return results, err
	}
	if err := json.Unmarshal(raw, &results); err != nil {
		return results, fmt.Errorf("parse %s: %w", path, err)
	}
	return results, nil
}

func scenariosByName(results resultsFile) map[string]scenarioResult {
	out := make(map[string]scenarioResult, len(results.Scenarios))
	for _, sc := range results.Scenarios {
		out[sc.Name] = sc
	}
	return out
}

func ratio(numerator, denominator float64) string {
	if denominator == 0 {
		return "-"
	}
	return fmt.Sprintf("%.2fx", numerator/denominator)
}

func printMemoryRow(label string, node, goBytes int64) {
	fmt.Printf("| %s | %.1f | %.1f | %s |\n",
		label,
		float64(node)/(1024*1024),
		float64(goBytes)/(1024*1024),
		ratio(float64(goBytes), float64(node)),
	)
}
