// Dumps xrefs + decompilation for functions that reference given strings.
// Usage: -postScript DumpGateway.java <outFile> <keywordsFile>
// keywordsFile: one keyword per line; lines are matched as substrings of defined string data.
import ghidra.app.script.GhidraScript;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import ghidra.program.model.symbol.*;
import ghidra.app.decompiler.*;
import java.io.*;
import java.nio.file.*;
import java.util.*;

public class DumpGateway extends GhidraScript {
    public void run() throws Exception {
        String outPath = getScriptArgs().length > 0 ? getScriptArgs()[0] : "dump.txt";
        List<String> keywords = new ArrayList<>();
        if (getScriptArgs().length > 1) {
            for (String line : Files.readAllLines(Paths.get(getScriptArgs()[1]))) {
                if (!line.trim().isEmpty()) keywords.add(line.trim());
            }
        }
        PrintWriter out = new PrintWriter(new FileWriter(outPath));
        DecompInterface decomp = new DecompInterface();
        decomp.toggleCCode(true);
        decomp.toggleSyntaxTree(true);
        decomp.openProgram(currentProgram);

        Listing listing = currentProgram.getListing();
        DataIterator di = listing.getDefinedData(true);
        Set<Function> funcs = new LinkedHashSet<>();
        Map<Function, Set<String>> why = new HashMap<>();
        int scanned = 0;
        while (di.hasNext()) {
            Data d = di.next();
            Object v = d.getValue();
            if (!(v instanceof String)) continue;
            String s = (String) v;
            for (String k : keywords) {
                if (s.contains(k) && s.length() < 400) {
                    Address a = d.getAddress();
                    Reference[] refs = currentProgram.getReferenceManager().getReferencesTo(a);
                    for (Reference r : refs) {
                        Address from = r.getFromAddress();
                        Function f = listing.getFunctionContaining(from);
                        if (f != null) {
                            funcs.add(f);
                            why.computeIfAbsent(f, x -> new LinkedHashSet<>()).add(k);
                        }
                    }
                    break;
                }
            }
            scanned++;
        }
        out.println("// scanned data entries: " + scanned + ", matched functions: " + funcs.size());
        println("DumpGateway: matched functions = " + funcs.size());
        for (Function f : funcs) {
            out.println();
            out.println("// =========================================================");
            out.println("// FUNC " + f.getName() + " @ " + f.getEntryPoint() + "  keywords=" + why.get(f));
            out.println("// =========================================================");
            try {
                DecompileResults res = decomp.decompileFunction(f, 120, monitor);
                if (res != null && res.decompileCompleted()) {
                    out.println(res.getDecompiledFunction().getC());
                } else {
                    out.println("// decompile failed: " + (res == null ? "null" : res.getErrorMessage()));
                }
            } catch (Exception e) {
                out.println("// decompile exception: " + e);
            }
            out.flush();
        }
        out.close();
        decomp.dispose();
    }
}
