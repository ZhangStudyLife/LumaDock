#include "icons.hpp"
#include <iostream>
static_assert(sizeof(void *) == 8);
int main()
{
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    try
    {
        luma::Icons icons;
        std::string line;
        while (std::getline(std::cin, line))
        {
            try
            {
                auto result = icons.get(luma::json::parse(line));
                result.info["png"] = icons.png(result.image);
                std::cout << result.info.dump() << std::endl;
            }
            catch (const std::exception &)
            {
                std::cout << "{\"error\":\"icon-resolution\"}" << std::endl;
            }
        }
    }
    catch (...)
    {
        return 1;
    }
    CoUninitialize();
}
